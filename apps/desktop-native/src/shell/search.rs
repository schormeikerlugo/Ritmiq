//! External requests require an explicit search. Only metadata goes into a result.
use super::{remote::Session, social::Shared, store::Result, *};
use gtk::gio;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct Online {
    serial: Cell<u64>,
    query: RefCell<String>,
    results: RefCell<Option<Result<Results>>>,
    cancel: RefCell<Option<Arc<AtomicBool>>>,
}

impl Online {
    pub fn reset(&self) {
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.serial.set(self.serial.get().wrapping_add(1));
        self.query.take();
        self.results.take();
    }
}

#[derive(Default)]
struct Results {
    tracks: Vec<Shared>,
    channels: Vec<String>,
    lists: Vec<(String, String)>,
    preview: Option<(String, usize)>,
}

#[derive(Debug, PartialEq)]
enum PlaylistLink {
    Spotify(String),
    Youtube(String),
}
fn playlist_link(raw: &str) -> Option<PlaylistLink> {
    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    match url.host_str()? {
        "open.spotify.com" => {
            let parts = url.path().trim_matches('/').split('/').collect::<Vec<_>>();
            let id = match parts.as_slice() {
                ["playlist", id] => *id,
                [lang, "playlist", id] if lang.starts_with("intl-") => *id,
                _ => return None,
            };
            (id.len() == 22 && id.bytes().all(|c| c.is_ascii_alphanumeric()))
                .then(|| PlaylistLink::Spotify(id.into()))
        }
        "www.youtube.com" | "youtube.com" | "music.youtube.com" | "m.youtube.com"
            if url.path() == "/playlist" =>
        {
            let id = url.query_pairs().find(|(k, _)| k == "list")?.1;
            valid_list(&id).then(|| PlaylistLink::Youtube(id.into_owned()))
        }
        _ => None,
    }
}
fn valid_list(id: &str) -> bool {
    (10..=96).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn best_match(row: &Value, choices: Vec<Shared>) -> Option<Shared> {
    let title = model::fold(row["title"].as_str()?);
    let artist = model::fold(row["artist"].as_str()?);
    let length = row["durationMs"].as_u64().map(|n| n / 1000);
    let tokens = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<HashSet<_>>()
    };
    let title = tokens(&title);
    let artist = tokens(&artist);
    choices
        .into_iter()
        .filter_map(|t| {
            let candidate = tokens(&model::fold(&format!(
                "{} {}",
                t.artist.as_deref().unwrap_or_default(),
                t.title
            )));
            let hits = title.intersection(&candidate).count();
            if hits == 0 || hits * 4 < title.len() * 3 || artist.is_disjoint(&candidate) {
                return None;
            }
            let gap = length
                .zip(t.duration_seconds)
                .map_or(10, |(a, b)| a.abs_diff(b));
            if gap > 20 {
                return None;
            }
            Some((
                hits * 20 + artist.intersection(&candidate).count() * 10 + 20 - gap as usize,
                t,
            ))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, t)| t)
}

fn video_link(input: &str) -> Result<Option<String>> {
    if !input.contains("://") {
        return Ok(None);
    }
    let bad = "Pega un enlace de vídeo válido de YouTube.";
    let url = reqwest::Url::parse(input).map_err(|_| bad)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(bad.into());
    }
    let id = match url.host_str() {
        Some("youtu.be") => Some(url.path().trim_start_matches('/').to_owned()),
        Some("youtube.com" | "www.youtube.com" | "music.youtube.com" | "m.youtube.com") => {
            match url.path() {
                "/watch" => url
                    .query_pairs()
                    .find(|(k, _)| k == "v")
                    .map(|(_, v)| v.into_owned()),
                p => ["/shorts/", "/embed/", "/live/"]
                    .iter()
                    .find_map(|s| p.strip_prefix(s).map(str::to_owned)),
            }
        }
        _ => None,
    };
    id.filter(|s| sync::valid_video(s))
        .map(Some)
        .ok_or_else(|| bad.into())
}

pub(super) fn item(v: &Value) -> Option<Shared> {
    let value = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| v[*key].as_str())
            .map(str::trim)
            .map(str::to_owned)
    };
    let track = Shared {
        yt_id: value(&["ytId", "id", "yt_id"])?,
        title: value(&["title"])?,
        artist: value(&["artist", "uploader"]),
        duration_seconds: ["duration", "durationSeconds", "duration_seconds"]
            .iter()
            .find_map(|key| v[*key].as_f64())
            .map(|n| n.round() as u64),
    };
    track.valid().then_some(track)
}

fn parse(payload: &Value) -> Results {
    let mut ids = HashSet::new();
    let list = |key: &str| payload[key].as_array().into_iter().flatten();
    let tracks = ["known", "videos", "items", "tracks"]
        .into_iter()
        .flat_map(list)
        .filter_map(item)
        .filter(|t| ids.insert(t.yt_id.clone()))
        .take(200)
        .collect();
    let channels = list("channels")
        .filter_map(|c| c["title"].as_str())
        .take(5)
        .map(str::to_owned)
        .collect();
    let lists = list("playlists")
        .filter_map(|v| {
            let id = v["id"].as_str()?;
            valid_list(id).then_some((v["title"].as_str()?.to_owned(), id.to_owned()))
        })
        .take(8)
        .collect();
    Results {
        tracks,
        channels,
        lists,
        preview: None,
    }
}

impl Session {
    fn preview_list(&self, link: PlaylistLink, cancel: &AtomicBool) -> Result<Results> {
        let mut result = Results::default();
        let mut seen = HashSet::new();
        let (payload, spotify) = match link {
            PlaylistLink::Youtube(id) => (
                self.get::<Value>("functions/v1/yt-playlist-resolve", &[("id", id)])?,
                false,
            ),
            PlaylistLink::Spotify(id) => {
                let base = if cortex::available(&self.api.http) {
                    cortex::HOME
                } else {
                    remote::CORTEX
                };
                let res = self
                    .api
                    .http
                    .get(format!("{base}/spotify/playlist"))
                    .query(&[("url", format!("https://open.spotify.com/playlist/{id}"))])
                    .send()
                    .and_then(|r| r.error_for_status())
                    .map_err(|_| "No se pudo leer la playlist pública de Spotify desde Cortex.")?;
                (
                    serde_json::from_reader(std::io::Read::take(res, 4_194_304))
                        .map_err(|_| "Respuesta de Spotify no válida.")?,
                    true,
                )
            }
        };
        let rows = payload["tracks"]
            .as_array()
            .ok_or("Playlist sin canciones.")?;
        let title = payload[if spotify { "name" } else { "title" }]
            .as_str()
            .unwrap_or("Playlist importada")
            .to_owned();
        for row in rows.iter().take(200) {
            if cancel.load(Ordering::Relaxed) {
                return Err("Importación cancelada.".into());
            }
            let matched = if spotify {
                let (Some(artist), Some(name)) = (row["artist"].as_str(), row["title"].as_str())
                else {
                    continue;
                };
                let data = self.get::<Value>(
                    "functions/v1/search-youtube",
                    &[
                        ("type", "videos".into()),
                        ("max", "5".into()),
                        ("q", format!("{artist} {name} Topic")),
                    ],
                )?;
                best_match(row, parse(&data).tracks)
            } else {
                item(row)
            };
            if let Some(t) = matched
                && seen.insert(t.yt_id.clone())
            {
                result.tracks.push(t);
            }
        }
        result.preview = Some((title, rows.len()));
        Ok(result)
    }
    fn lookup(&self, query: &str) -> Result<Results> {
        if query.is_empty() || query.len() > 1024 {
            return Err("Revisa la búsqueda.".into());
        }
        if let Some(id) = video_link(query)? {
            let base = if cortex::available(&self.api.http) {
                cortex::HOME
            } else {
                remote::CORTEX
            };
            let response = self
                .api
                .http
                .get(format!("{base}/yt/metadata"))
                .query(&[("q", &id)])
                .send();
            if let Ok(r) = response
                && r.status().is_success()
                && let Ok(v) = serde_json::from_reader::<_, Value>(std::io::Read::take(r, 262144))
                && let Some(track) = item(&v).filter(|t| t.yt_id == id)
            {
                return Ok(Results {
                    tracks: vec![track],
                    ..Default::default()
                });
            }
            let mut result = parse(&self.get(
                "functions/v1/search-youtube",
                &[("q", id.clone()), ("type", "videos".into())],
            )?);
            result.tracks.retain(|t| t.yt_id == id);
            if result.tracks.is_empty() {
                return Err("No se pudo identificar ese vídeo.".into());
            }
            return Ok(result);
        }
        Ok(parse(&self.get(
            "functions/v1/search-youtube",
            &[("q", query.into()), ("type", "all".into())],
        )?))
    }
}

impl Shell {
    pub(super) fn search_online(self: &Rc<Self>, query: String) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        self.online.reset();
        let cancel = Arc::new(AtomicBool::new(false));
        self.online.cancel.replace(Some(cancel.clone()));
        let serial = self.online.serial.get();
        self.online.query.replace(query.clone());
        self.page(false);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || match playlist_link(&query) {
                Some(link) => api.preview_list(link, &cancel),
                None => api.lookup(&query),
            })
            .await
            .unwrap_or_else(|_| Err("Falló la búsqueda.".into()));
            let Some(s) = weak.upgrade().filter(|s| s.online.serial.get() == serial) else {
                return;
            };
            s.online.results.replace(Some(result));
            s.online.cancel.take();
            if matches!(&*s.view.borrow(),View::Search(q) if q==&*s.online.query.borrow()) {
                s.page(false);
            }
        });
    }
    pub(super) fn remote_results(self: &Rc<Self>, page: &gtk::Box, query: &str) {
        let importing = playlist_link(query).is_some();
        let launch = community::button(
            if importing {
                "Vista previa de playlist · Intro"
            } else {
                "Buscar en YouTube · Intro"
            },
            Icon::Search,
        );
        let q = query.to_owned();
        self.click(&launch, move |s| s.search_online(q.clone()));
        launch.set_halign(Align::Start);
        page.append(&launch);
        if self.online.query.borrow().as_str() != query {
            return;
        }
        let results = self.online.results.borrow();
        match results.as_ref() {
            None => {
                launch.set_sensitive(false);
                community::note(
                    page,
                    if importing {
                        "Comprobando canciones de la playlist…"
                    } else {
                        "Buscando música…"
                    },
                );
                let cancel = community::button("Cancelar", Icon::X);
                cancel.set_halign(Align::Start);
                self.click(&cancel, |s| {
                    s.online.reset();
                    s.page(false);
                });
                page.append(&cancel);
            }
            Some(Err(e)) => community::note(page, e),
            Some(Ok(found)) => {
                if let Some((title, count)) = &found.preview {
                    page.append(&text(title, "section-title"));
                    community::note(
                        page,
                        &format!(
                            "{} coincidencias únicas de {count} canciones. Se revisan hasta 200 por lista. Desmarca cualquier coincidencia incorrecta.",
                            found.tracks.len()
                        ),
                    );
                    let mut choices = Vec::new();
                    let list = column(4);
                    for t in &found.tracks {
                        let choice = gtk::CheckButton::builder().active(true).build();
                        let line = row(8);
                        line.append(&choice);
                        line.append(&text(
                            &format!("{} · {}", t.title, t.artist.as_deref().unwrap_or("")),
                            "track-title",
                        ));
                        choice.update_property(&[gtk::accessible::Property::Label(&t.title)]);
                        list.append(&line);
                        choices.push((choice, t.clone()));
                    }
                    let save = community::button("Importar selección", Icon::Plus);
                    save.set_halign(Align::Start);
                    save.set_sensitive(!choices.is_empty());
                    let title = title.clone();
                    self.click(&save, move |s| {
                        let tracks = choices
                            .iter()
                            .filter(|(b, _)| b.is_active())
                            .map(|(_, t)| t.clone())
                            .collect();
                        s.confirm_import(None, tracks, Some(title.clone()), false);
                    });
                    page.append(&save);
                    page.append(&list);
                    return;
                }
                if found.tracks.is_empty() {
                    community::note(page, "Sin canciones en YouTube.");
                }
                if !found.channels.is_empty() {
                    let channels = gtk::FlowBox::builder()
                        .selection_mode(gtk::SelectionMode::None)
                        .column_spacing(6)
                        .build();
                    for artist in &found.channels {
                        let b = ui::button(artist, None, ui::Variant::Subtle, ui::Size::Small);
                        let artist = artist.clone();
                        self.click(&b, move |s| {
                            s.search.set_text(&artist);
                            s.search_online(artist.clone());
                        });
                        channels.insert(&b, -1);
                    }
                    page.append(&channels);
                }
                self.result_tracks(page, &found.tracks);
                if !found.lists.is_empty() {
                    page.append(&label("Playlists de YouTube", "section-title"));
                }
                for (title, id) in &found.lists {
                    let link = format!("https://www.youtube.com/playlist?list={id}");
                    let b = gtk::Button::builder()
                        .child(&community::detail(Icon::ListMusic, title, "Ver playlist"))
                        .build();
                    self.click(&b, move |s| {
                        s.search.set_text(&link);
                        s.search_online(link.clone());
                    });
                    page.append(&b);
                }
            }
        }
    }
    pub(super) fn result_tracks(self: &Rc<Self>, page: &gtk::Box, tracks: &[Shared]) {
        let results = column(4);
        for track in tracks {
            let row = community::detail(
                Icon::Music,
                &track.title,
                track.artist.as_deref().unwrap_or("YouTube"),
            );
            if let Some(id) = self.catalog.borrow().by_video(&track.yt_id) {
                let play = ui::icon_button(Icon::Play, "Reproducir de mi biblioteca");
                self.click(&play, move |s| s.play(vec![id], 0));
                row.append(&play);
            } else {
                for (title, icon, play) in [
                    ("Guardar en biblioteca", Icon::Plus, false),
                    ("Guardar y reproducir", Icon::Play, true),
                ] {
                    let b = ui::icon_button(icon, title);
                    let track = track.clone();
                    self.click(&b, move |s| {
                        s.confirm_import(None, vec![track.clone()], None, play)
                    });
                    row.append(&b);
                }
            }
            results.append(&row);
        }
        page.append(&results);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_playlists_and_candidates() {
        let id = "1234567890123456789012";
        assert_eq!(
            playlist_link(&format!(
                "https://open.spotify.com/intl-es/playlist/{id}?si=ignored"
            )),
            Some(PlaylistLink::Spotify(id.into()))
        );
        assert!(
            playlist_link("https://open.spotify.com.evil/playlist/1234567890123456789012")
                .is_none()
        );
        let (api, server) = social::mock(
            uuid::Uuid::new_v4(),
            vec![(
                "GET /functions/v1/yt-playlist-resolve?",
                serde_json::json!({"title":"Lista","tracks":[{"ytId":"demo0000000","title":"A"},{"ytId":"demo0000000","title":"B"}]}),
            )],
        );
        let result = api
            .preview_list(PlaylistLink::Youtube(id.into()), &AtomicBool::new(false))
            .unwrap();
        server.join().unwrap();
        assert_eq!(result.tracks.len(), 1);
        let original = serde_json::json!({"title":"Noche","artist":"Atlas","durationMs":120000});
        let choices = parse(
            &serde_json::json!({"items":[{"id":"demo0000001","uploader":"Atlas","title":"Noche","duration":232},{"id":"demo0000002","uploader":"Atlas","title":"Noche","duration":121}]}),
        );
        assert_eq!(
            best_match(&original, choices.tracks).unwrap().yt_id,
            "demo0000002"
        );
    }
    #[test]
    fn links_are_never_passed_to_the_player() {
        for link in [
            "https://youtu.be/demo0000000?t=2",
            "https://www.youtube.com/watch?v=demo0000000",
            "https://music.youtube.com/shorts/demo0000000",
        ] {
            assert_eq!(video_link(link).unwrap().as_deref(), Some("demo0000000"));
        }
        for bad in [
            "file:///etc/hosts",
            "https://youtu.be.invalid/demo0000000",
            "https://youtube.com/watch?v=../x",
            "https://youtube.com@localhost/watch?v=demo0000000",
        ] {
            assert!(video_link(bad).is_err());
        }
    }
    #[test]
    fn search_merges_known_and_video_results() {
        let (api, server) = social::mock(
            uuid::Uuid::new_v4(),
            vec![(
                "GET /functions/v1/search-youtube?",
                serde_json::json!({
            "known":[{"ytId":"demo0000000","title":"A","artist":"Autor"}],
            "videos":[{"id":"demo0000000","title":"Duplicado"},{"id":"demo0000001","title":"B","duration":12.5},{"id":"bad","title":"Error"}],
            "channels":[{"title":"Autor"}]}),
            )],
        );
        let found = api.lookup("Autor").unwrap();
        assert_eq!(found.tracks.len(), 2);
        assert_eq!(found.tracks[0].title, "A");
        assert_eq!(found.tracks[1].duration_seconds, Some(13));
        assert_eq!(found.channels, ["Autor"]);
        assert!(server.join().unwrap()[0].0.contains("type=all"));
    }
}
