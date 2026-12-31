//! Quick suggestions and explicit searches exchange metadata only.
use super::{remote::Session, social::Shared, store::Result, *};
use gtk::gio;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[derive(Clone, Copy)]
pub(super) enum After {
    Save,
    Like,
    Download,
    Play,
}
impl After {
    pub fn caption(self) -> &'static str {
        match self {
            Self::Save => "Guardar",
            Self::Like => "Guardar y añadir a Favoritas",
            Self::Download => "Guardar y descargar",
            Self::Play => "Guardar y reproducir",
        }
    }
}

fn cache_key(query: &str) -> String {
    format!("songs-v2:{}", model::fold(query))
}

#[derive(Default)]
pub(super) struct Online {
    pub tab: Cell<usize>,
    loading_more: Cell<bool>,
    quick_only: Cell<bool>,
    serial: Cell<u64>,
    query: RefCell<String>,
    results: RefCell<Option<Result<Results>>>,
    cancel: RefCell<Option<Arc<AtomicBool>>>,
}

impl Online {
    pub fn show_library(&self, q: &str) -> bool {
        self.query.borrow().as_str() != q || self.tab.get() == 0 || self.tab.get() == 1
    }
    pub fn reset(&self) {
        self.tab.set(0);
        self.loading_more.set(false);
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.serial.set(self.serial.get().wrapping_add(1));
        self.query.take();
        self.quick_only.set(false);
        self.results.take();
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Results {
    needs_extras: bool,
    artist: Option<music::Artist>,
    releases: Vec<music::Release>,
    tracks: Vec<Shared>,
    evidence: std::collections::HashMap<String, ranking::Evidence>,
    references: Vec<ranking::Reference>,
    next: Option<String>,
    channels: Vec<String>,
    lists: Vec<(String, String)>,
    preview: Option<(String, usize)>,
}
impl Results {
    fn add_artist(&mut self, query: &str, artist: music::Artist, tracks: Vec<Value>) {
        let more = parse(&serde_json::json!({"music":tracks}));
        for t in more.tracks {
            if let Some(old) = self.tracks.iter_mut().find(|r| r.yt_id == t.yt_id) {
                if t.duration_seconds.is_some() {
                    old.duration_seconds = t.duration_seconds;
                }
                old.artist = t.artist;
            } else {
                self.tracks.push(t);
            }
        }
        for (id, extra) in more.evidence {
            let e = self.evidence.entry(id).or_default();
            e.music |= extra.music;
            if extra.artist_id.is_some() {
                e.artist_id = extra.artist_id;
            }
            if extra.cover.is_some() {
                e.cover = extra.cover;
            }
            if !extra.album.is_empty() {
                e.album = extra.album;
            }
        }
        self.artist = Some(artist);
        ranking::rank(
            query,
            &mut self.tracks,
            &mut self.evidence,
            &self.references,
        );
    }

    fn primary(&self, t: &Shared) -> bool {
        !self.evidence.get(&t.yt_id).is_some_and(|e| e.separate)
            && self.artist.as_ref().is_none_or(|a| {
                if let Some(id) = self
                    .evidence
                    .get(&t.yt_id)
                    .and_then(|e| e.artist_id.as_ref())
                {
                    return id == &a.id;
                }
                t.artist
                    .as_deref()
                    .is_some_and(|name| search_index::clean(name) == search_index::clean(&a.name))
            })
    }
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

fn best_match(row: &Value, mut choices: Results) -> Option<Shared> {
    let title = model::fold(row["title"].as_str()?);
    let artist = model::fold(row["artist"].as_str()?);
    let length = row["durationMs"]
        .as_u64()
        .map(|n| n / 1000)
        .filter(|n| *n > 0);
    let reference = ranking::Reference {
        title: title.clone(),
        artist: artist.clone(),
        album: String::new(),
        seconds: length.unwrap_or_default(),
        source: "Spotify".into(),
        isrc: None,
    };
    ranking::rank(
        &format!("{artist} {title}"),
        &mut choices.tracks,
        &mut choices.evidence,
        &[reference],
    );
    let tokens = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<HashSet<_>>()
    };
    let title = tokens(&title);
    let artist = tokens(&artist);
    choices
        .tracks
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
            if gap > 10
                || choices.evidence[&t.yt_id].separate
                || !ranking::compatible(row["title"].as_str()?, &choices.evidence[&t.yt_id].kind)
            {
                return None;
            }
            Some((
                choices.evidence[&t.yt_id].score
                    + (hits * 20 + artist.intersection(&candidate).count() * 10 + 20 - gap as usize)
                        as i32,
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
    let mut evidence = std::collections::HashMap::<String, ranking::Evidence>::new();
    let list = |key: &str| payload[key].as_array().into_iter().flatten();
    let mut tracks = Vec::new();
    let mut releases = vec![];
    let mut release_ids = HashSet::new();
    for key in ["music", "known", "videos", "items", "tracks"] {
        for raw in list(key).take(200) {
            if let Some(t) = item(raw) {
                if key == "music"
                    && let (Some(id), Some(name), Some(artist)) = (
                        raw["albumId"].as_str(),
                        raw["album"].as_str(),
                        t.artist.as_deref(),
                    )
                    && id.starts_with("MPRE")
                    && !name.is_empty()
                    && release_ids.insert(id.to_owned())
                {
                    releases.push(music::Release {
                        id: id.into(),
                        title: name.into(),
                        artist: artist.into(),
                        year: String::new(),
                        single: false,
                        cover: raw["albumCover"]
                            .as_str()
                            .filter(|s| music::valid_art(s))
                            .map(str::to_owned),
                    });
                }
                evidence
                    .entry(t.yt_id.clone())
                    .or_default()
                    .merge(raw, key == "known");
                if ids.insert(t.yt_id.clone()) {
                    tracks.push(t);
                } else if let Some(old) = tracks.iter_mut().find(|v| v.yt_id == t.yt_id) {
                    if t.duration_seconds.is_some()
                        && (old.duration_seconds.is_none() || !evidence[&t.yt_id].music)
                    {
                        old.duration_seconds = t.duration_seconds;
                    }
                    if old.artist.is_none() {
                        old.artist = t.artist;
                    }
                }
            }
        }
    }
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
        needs_extras: payload["cortex"] == true,
        releases,
        artist: None,
        tracks,
        evidence,
        references: list("references")
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .take(32)
            .collect(),
        next: payload["musicContinuation"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| format!("music:{s}"))
            .or_else(|| {
                payload["videosContinuation"]
                    .as_str()
                    .or_else(|| payload["continuation"].as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            }),
        channels,
        lists,
        preview: None,
    }
}

impl Session {
    fn music_query(&self, query: &str, full: bool) -> Result<Value> {
        let native = self.realtime_url().is_ok() && query.chars().count() <= 160;
        let edge = || {
            self.search_metadata(&[
                ("q", query.to_owned()),
                ("type", if full { "all" } else { "videos" }.into()),
                (
                    "music",
                    if full && native {
                        "native"
                    } else if full {
                        "1"
                    } else {
                        "quick"
                    }
                    .into(),
                ),
            ])
        };
        if !native {
            return edge();
        }
        if !quick_search::private_input(query)
            && let Ok(mut data) =
                self.cortex::<Value>("music", serde_json::json!({"query":query,"quick":!full}))
            && data["music"].as_array().is_some_and(|s| !s.is_empty())
        {
            data["cortex"] = true.into();
            return Ok(data);
        }
        if let Ok(page) = music::search(&self.api.http, query, None)
            && !page.items.is_empty()
        {
            return Ok(
                serde_json::json!({"music":page.items,"musicContinuation":page.next,"direct":true}),
            );
        }
        if full && self.route.allow_fallback() {
            edge()
        } else {
            Err("El catálogo no respondió. Se mantiene la búsqueda local.".into())
        }
    }
    // Older Edge deployments do not yet include reference lengths. Cortex
    // already exposes metadata-only matches, without a stream or a download.
    fn reference_fallback(&self, track: &Shared) -> Vec<ranking::Reference> {
        let Some(artist) = track.artist.as_deref().filter(|s| !s.trim().is_empty()) else {
            return vec![];
        };
        if self.realtime_url().is_err() {
            return vec![];
        }
        let base = self.route.direct(&self.api.http).unwrap_or(remote::CORTEX);
        let request = self
            .api
            .http
            .get(format!("{base}/art/candidates"))
            .query(&[("title", track.title.as_str()), ("artist", artist)])
            .timeout(std::time::Duration::from_millis(1700))
            .send();
        let Ok(response) = request.and_then(|r| r.error_for_status()) else {
            return vec![];
        };
        let Ok(data) =
            serde_json::from_reader::<_, Value>(std::io::Read::take(response, 512 * 1024))
        else {
            return vec![];
        };
        data["candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                Some(ranking::Reference {
                    title: v["title"].as_str()?.into(),
                    artist: v["artist"].as_str()?.into(),
                    album: v["album"].as_str().unwrap_or_default().into(),
                    seconds: v["durationSeconds"].as_u64()?,
                    source: v["source"].as_str().unwrap_or("Cortex").into(),
                    isrc: None,
                })
            })
            .take(8)
            .collect()
    }

    fn preview_list(&self, link: PlaylistLink, cancel: &AtomicBool) -> Result<Results> {
        let mut result = Results::default();
        let mut seen = HashSet::new();
        let (payload, spotify) = match link {
            PlaylistLink::Youtube(id) => (
                self.get::<Value>("functions/v1/yt-playlist-resolve", &[("id", id)])?,
                false,
            ),
            PlaylistLink::Spotify(id) => {
                if let Ok(value) = self.cortex::<Value>("spotify", serde_json::json!({"id":id})) {
                    (value, true)
                } else {
                    let base = self.route.direct(&self.api.http).unwrap_or(remote::CORTEX);
                    let res = self
                        .api
                        .http
                        .get(format!("{base}/spotify/playlist"))
                        .query(&[("url", format!("https://open.spotify.com/playlist/{id}"))])
                        .send()
                        .and_then(|r| r.error_for_status())
                        .map_err(
                            |_| "No se pudo leer la playlist pública de Spotify desde Cortex.",
                        )?;
                    (
                        serde_json::from_reader(std::io::Read::take(res, 4_194_304))
                            .map_err(|_| "Respuesta de Spotify no válida.")?,
                        true,
                    )
                }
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
                let data = self.music_query(&format!("{artist} {name}"), false)?;
                best_match(row, parse(&data))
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
    fn lookup(&self, query: &str, full: bool) -> Result<Results> {
        if query.is_empty() || query.len() > 1024 {
            return Err("Revisa la búsqueda.".into());
        }
        if let Some(id) = video_link(query)? {
            if let Some(metadata) = self.personal_metadata(&id)?
                && let Some(track) = item(&metadata).filter(|t| t.yt_id == id)
            {
                return Ok(Results {
                    tracks: vec![track],
                    ..Default::default()
                });
            }
            if let Ok(metadata) = self.cortex::<Value>("metadata", serde_json::json!({"video":id}))
                && let Some(track) = item(&metadata).filter(|t| t.yt_id == id)
            {
                return Ok(Results {
                    tracks: vec![track],
                    ..Default::default()
                });
            }
            let base = self.route.direct(&self.api.http).unwrap_or(remote::CORTEX);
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
        let payload = self.music_query(query, full)?;
        let mut found = parse(&payload);
        found.needs_extras |= payload["direct"] == true;
        if let Some(items) = payload["music"].as_array()
            && let Some((id, name)) = music::exact_artist(query, items)
        {
            found.artist = Some(music::Artist {
                id,
                name,
                ..Default::default()
            });
        }
        if full && !found.tracks.is_empty() {
            if found.references.is_empty() && payload["cortex"] != true {
                ranking::rank(query, &mut found.tracks, &mut found.evidence, &[]);
                found.references = self.reference_fallback(&found.tracks[0]);
            }
            let ids = found
                .tracks
                .iter()
                .map(|t| t.yt_id.as_str())
                .collect::<Vec<_>>();
            if payload["cortex"] != true
                && let Ok(rows) = self.post::<Value>(
                    "rest/v1/rpc/audio_versions",
                    serde_json::json!({"p_videos":ids}),
                )
                && let Some(map) = rows.as_object()
            {
                for (id, info) in map {
                    if let Some(e) = found.evidence.get_mut(id) {
                        e.merge(info, false);
                    }
                    if info["approved"] == true
                        && let Some(seconds) = info["reference"].as_u64().filter(|n| *n > 0)
                    {
                        let field = |key: &str| info[key].as_str().unwrap_or_default().to_owned();
                        found.references.push(ranking::Reference {
                            title: field("title"),
                            artist: field("artist"),
                            album: field("album"),
                            seconds,
                            source: "Ritmiq".into(),
                            isrc: info["isrc"].as_str().map(str::to_owned),
                        });
                    }
                }
            }
        }
        ranking::rank(
            query,
            &mut found.tracks,
            &mut found.evidence,
            &found.references,
        );
        Ok(found)
    }
}

impl Shell {
    pub(super) fn find_alternative(self: &Rc<Self>, title: &str, artist: &str, original: &str) {
        let query = format!("{artist} {title}");
        let original = original.to_owned();
        self.social_task(move |api|{
            let found=api.lookup(&query,true)?;
            Ok(found.tracks.iter().filter(|t|t.yt_id!=original && found.primary(t))
                .take(8).cloned().collect::<Vec<_>>())
        },move |s,tracks|{
            if tracks.is_empty(){s.notify("No se encontraron otras versiones de esta canción.");return}
            let Some((win,body))=s.form_window("Otras versiones")else{return};
            community::note(&body,"Elige una versión para guardarla por separado. La canción original y las playlists se conservan.");
            let candidates=column(8);
            let epoch=s.cloud.epoch.get();
            for track in tracks{
                let info=community::detail(Icon::Music,&track.title,&format!("{} · {}",track.artist.as_deref().unwrap_or_default(),quick_search::duration(track.duration_seconds)));
                let add=ui::icon_button(Icon::Download,"Guardar y descargar esta versión");
                let parent=win.downgrade();
                s.click(&add,move|s|{
                    if let Some(win)=parent.upgrade(){win.close()}
                    if s.cloud.epoch.get()==epoch{
                        s.import_then(None,vec![track.clone()],None,After::Download);
                    }
                });
                info.append(&add);
                candidates.append(&info);
            }
            let viewport=scroll("devices");
            viewport.set_min_content_height(260);
            viewport.set_child(Some(&candidates));
            body.append(&viewport);win.present();
        });
    }
    // Break ties with local preferences only after evaluating the recording.
    // Keep these signals on this device and out of shared metadata.
    fn personalize(&self, found: &mut Results) {
        let catalog = self.catalog.borrow();
        let mut lookup = std::collections::HashMap::new();
        for (&id, t) in &catalog.cloud.tracks {
            if let Some(yt) = &t.yt
                && catalog.library.contains(&id)
            {
                lookup.insert(yt.as_str(), id);
            }
        }
        found.tracks.sort_by_cached_key(|t| {
            let score = found.evidence.get(&t.yt_id).map_or(0, |e| e.score);
            let local = lookup.get(t.yt_id.as_str()).map(|&id| {
                (
                    catalog.liked(id),
                    catalog.downloaded.contains(&id),
                    catalog.media[id].plays,
                )
            });
            let pos = found
                .artist
                .as_ref()
                .and_then(|a| a.top.iter().position(|id| *id == t.yt_id))
                .filter(|_| {
                    !found
                        .evidence
                        .get(&t.yt_id)
                        .is_some_and(|e| e.warning || e.separate)
                });
            (pos.unwrap_or(usize::MAX), std::cmp::Reverse((score, local)))
        });
    }
    pub(super) fn clear_search_cache(&self) {
        self.online.reset();
        if let Some(db) = self.cloud.store.borrow().as_ref() {
            db.clear_search(&self.owner());
        }
    }
    pub(super) fn restore_search(&self, query: &str) {
        if self.has_search(query) || quick_search::private_input(query) {
            return;
        }
        let key = cache_key(query);
        let cached = self
            .cloud
            .store
            .borrow()
            .as_ref()
            .and_then(|db| db.read_search(&self.owner(), &key));
        if let Some(mut found) = cached.and_then(|v| serde_json::from_str::<Results>(&v).ok()) {
            self.personalize(&mut found);
            self.online.reset();
            self.online.query.replace(query.into());
            self.online.results.replace(Some(Ok(found)));
        }
    }
    pub(super) fn quick_caption(&self, t: &Shared) -> String {
        self.online
            .results
            .borrow()
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|r| r.evidence.get(&t.yt_id))
            .map_or_else(|| t.artist.clone().unwrap_or_default(), |e| e.caption(t))
    }
    pub(super) fn quick_hits(&self, query: &str) -> Vec<Shared> {
        if self.online.query.borrow().as_str() != query {
            return vec![];
        }
        self.online
            .results
            .borrow()
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map(|hits| {
                let mut groups = HashSet::new();
                hits.tracks
                    .iter()
                    .filter(|t| hits.primary(t))
                    .filter(|t| self.catalog.borrow().by_video(&t.yt_id).is_none())
                    .filter(|t| {
                        hits.evidence
                            .get(&t.yt_id)
                            .is_none_or(|e| e.group.is_empty() || groups.insert(&e.group))
                    })
                    .take(3)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn has_search(&self, query: &str) -> bool {
        !self.online.quick_only.get()
            && self.online.query.borrow().as_str() == query
            && !matches!(*self.online.results.borrow(), Some(Err(_)))
    }

    pub(super) fn quick_lookup(self: &Rc<Self>, query: String) {
        self.restore_search(&query);
        self.show_quick();
        if !self.has_search(&query) {
            self.request_search(query, false);
        }
    }
    pub(super) fn search_online(self: &Rc<Self>, query: String) {
        self.dismiss_search();
        self.remember_query(&query);
        self.request_search(query, true);
    }
    fn request_search(self: &Rc<Self>, query: String, full: bool) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let prior =
            if full && self.online.quick_only.get() && self.online.query.borrow().as_str() == query
            {
                self.online.results.take().filter(Result::is_ok)
            } else {
                None
            };
        self.online.reset();
        self.online.results.replace(prior);
        self.online.quick_only.set(!full);
        let cancel = Arc::new(AtomicBool::new(false));
        self.online.cancel.replace(Some(cancel.clone()));
        let serial = self.online.serial.get();
        self.online.query.replace(query.clone());
        if full {
            self.page(false);
        }
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let mut result = gio::spawn_blocking(move || match playlist_link(&query) {
                Some(link) => api.preview_list(link, &cancel),
                None => api.lookup(&query, full),
            })
            .await
            .unwrap_or_else(|_| Err("Falló la búsqueda.".into()));
            let Some(s) = weak.upgrade().filter(|s| s.online.serial.get() == serial) else {
                return;
            };
            if let Ok(found) = &mut result
                && found.preview.is_none()
            {
                s.personalize(found);
                if full && let Some(artist) = found.artist.clone() {
                    s.expand_artist(artist, serial);
                }
            }
            if full
                && let Ok(found) = &result
                && found.preview.is_none()
                && !found.tracks.is_empty()
                && !quick_search::private_input(&s.online.query.borrow())
                && let Some(db) = s.cloud.store.borrow().as_ref()
                && let Ok(data) = serde_json::to_string(found)
            {
                let _ = db.save_search(&s.owner(), &cache_key(&s.online.query.borrow()), &data);
            }
            s.online.results.replace(Some(result));
            s.online.cancel.take();
            if s.quick.visible() {
                s.show_quick();
            } else if matches!(&*s.view.borrow(),View::Search(q) if q==&*s.online.query.borrow()) {
                s.page(false);
            }
        });
    }
    fn expand_artist(self: &Rc<Self>, artist: music::Artist, serial: u64) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        if api.realtime_url().is_err() {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let Ok(Ok((artist, tracks))) =
                gio::spawn_blocking(move || api.artist_catalogue(artist)).await
            else {
                return;
            };
            let Some(s) = weak.upgrade().filter(|s| s.online.serial.get() == serial) else {
                return;
            };
            let query = s.online.query.borrow().clone();
            {
                let mut results = s.online.results.borrow_mut();
                let Some(Ok(found)) = results.as_mut() else {
                    return;
                };
                found.add_artist(&query, artist, tracks);
                s.personalize(found);
                if !quick_search::private_input(&query)
                    && let Some(db) = s.cloud.store.borrow().as_ref()
                    && let Ok(data) = serde_json::to_string(found)
                {
                    let _ = db.save_search(&s.owner(), &cache_key(&query), &data);
                }
            }
            if matches!(&*s.view.borrow(),View::Search(q) if *q==query) {
                s.page(false);
            }
        });
    }

    fn catalog_picture(&self, url: Option<&str>, size: i32, artist: bool) -> gtk::Image {
        let picture = if artist { Icon::User } else { Icon::Disc3 }.image(size / 2);
        picture.set_size_request(size, size);
        picture.set_halign(Align::Center);
        picture.set_valign(Align::Center);
        picture.set_overflow(gtk::Overflow::Hidden);
        picture.add_css_class("cover");
        picture.add_css_class("tint-4");
        if artist {
            picture.add_css_class("avatar");
        }
        if let Some(raw) = url.filter(|s| music::valid_art(s))
            && let Some(api) = self.cloud.session.borrow().as_ref()
            && (!cfg!(test) || api.realtime_url().is_ok())
        {
            let cache = Rc::downgrade(&self.cloud.art.borrow());
            let http = api.api.http.clone();
            let raw = raw.to_owned();
            picture.connect_map(move |img| {
                if let Some(art) = cache.upgrade() {
                    art.bind_storage(&http, &raw, img)
                }
            });
            picture.connect_paintable_notify(move |img| img.set_pixel_size(size));
        }
        picture
    }

    fn releases(&self, found: &Results) -> Vec<music::Release> {
        let mut albums = Vec::new();
        let mut seen = HashSet::new();
        for release in found
            .artist
            .iter()
            .flat_map(|a| a.albums.iter())
            .chain(&found.releases)
        {
            if found.artist.as_ref().is_some_and(|a| {
                search_index::clean(&a.name) != search_index::clean(&release.artist)
            }) {
                continue;
            }
            if seen.insert(release.id.clone()) {
                albums.push(release.clone());
            }
        }
        albums
    }

    fn release_shelf(self: &Rc<Self>, page: &gtk::Box, items: &[music::Release], singles: bool) {
        let cards = row(12);
        cards.set_halign(Align::Start);
        for release in items.iter().filter(|r| r.single == singles) {
            let card = column(5);
            card.append(&self.catalog_picture(release.cover.as_deref(), 132, false));
            card.append(&text(&release.title, "card-title"));
            let subtitle = if release.year.is_empty() {
                release.artist.clone()
            } else {
                format!("{} · {}", release.year, release.artist)
            };
            card.append(&text(&subtitle, "card-artist"));
            let button = gtk::Button::builder()
                .child(&card)
                .width_request(150)
                .hexpand(false)
                .css_classes(["music-card"])
                .build();
            name(&button, &format!("Ver canciones de {}", release.title));
            self.link(
                &button,
                View::MusicAlbum {
                    artist: release.artist.clone(),
                    title: release.title.clone(),
                    id: release.id.clone(),
                },
            );
            cards.append(&button);
        }
        if cards.first_child().is_some() {
            let section = column(10);
            section.append(&label(
                if singles {
                    "Sencillos y EP"
                } else {
                    "Álbumes"
                },
                "shelf-title",
            ));
            section.append(
                &gtk::ScrolledWindow::builder()
                    .child(&cards)
                    .vscrollbar_policy(PolicyType::Never)
                    .hscrollbar_policy(PolicyType::Automatic)
                    .height_request(211)
                    .build(),
            );
            page.append(&section);
        }
    }

    pub(super) fn music_album(
        self: &Rc<Self>,
        page: &gtk::Box,
        artist: String,
        title: String,
        id: String,
    ) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        page.append(&self.back_button());
        let release = self
            .online
            .results
            .borrow()
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|r| self.releases(r).into_iter().find(|a| a.id == id))
            .unwrap_or_else(|| music::Release {
                id: id.clone(),
                title: title.clone(),
                artist: artist.clone(),
                year: String::new(),
                single: false,
                cover: None,
            });
        let hero = row(20);
        hero.append(&self.catalog_picture(release.cover.as_deref(), 128, false));
        let info = column(6);
        info.set_valign(Align::Center);
        info.append(&label(
            if release.single {
                "SENCILLO / EP"
            } else {
                "ÁLBUM"
            },
            "quick-heading",
        ));
        info.append(&text(&title, "section-title"));
        info.append(&text(&artist, "secondary"));
        hero.append(&info);
        page.append(&hero);
        let target = column(6);
        page.append(&target);
        let key = format!("release-v1:{id}");
        let cached = self
            .cloud
            .store
            .borrow()
            .as_ref()
            .and_then(|db| db.read_search(&self.owner(), &key));
        if let Some(rows) = cached.and_then(|data| serde_json::from_str::<Vec<Value>>(&data).ok()) {
            self.album_rows(&target, &title, rows);
            return;
        }
        community::note(&target, "Consultando canciones del álbum…");
        let slot = target.downgrade();
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || api.release_tracks(&release)).await;
            let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) else {
                return;
            };
            let Some(target) = slot.upgrade() else { return };
            clear(&target);
            if let Ok(Ok(rows)) = result {
                if let Some(db) = s.cloud.store.borrow().as_ref()
                    && let Ok(data) = serde_json::to_string(&rows)
                {
                    let _ = db.save_search(&s.owner(), &key, &data);
                }
                s.album_rows(&target, &title, rows);
            } else {
                community::note(
                    &target,
                    "No se pudo consultar el álbum. Revisa la conexión.",
                );
                let retry = community::button("Reintentar", Icon::RefreshCw);
                s.click(&retry, |s| s.page(false));
                target.append(&retry);
            }
        });
    }
    fn album_rows(self: &Rc<Self>, target: &gtk::Box, title: &str, rows: Vec<Value>) {
        let mut found = parse(&serde_json::json!({"music":rows}));
        let order = found.tracks.clone();
        ranking::rank(title, &mut found.tracks, &mut found.evidence, &[]);
        let selected = order
            .into_iter()
            .filter(|t| found.primary(t))
            .collect::<Vec<_>>();
        if selected.is_empty() {
            community::note(target, "Sin pistas individuales disponibles.");
            return;
        }
        let header = row(12);
        header.append(&text(&format!("{} pistas", selected.len()), "secondary"));
        let save = community::button("Guardar como playlist", Icon::Plus);
        let tracks = selected.clone();
        let title = title.to_owned();
        self.click(&save, move |s| {
            s.confirm_import(None, tracks.clone(), Some(title.clone()), false)
        });
        header.append(&save);
        target.append(&header);
        for (i, t) in selected.iter().enumerate() {
            let line = row(6);
            line.append(&label(&(i + 1).to_string(), "time"));
            line.append(&self.search_row(t, found.evidence.get(&t.yt_id), false));
            target.append(&line);
        }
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
        if self.online.query.borrow().as_str() != query {
            page.append(&launch);
            return;
        }
        let results = self.online.results.borrow();
        match results.as_ref() {
            None => {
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
            Some(Err(e)) => {
                community::note(page, e);
                page.append(&launch);
            }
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
                self.results_page(page, query, found);
            }
        }
    }
    fn extra_results(self: &Rc<Self>) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let Some(Ok(found)) = &mut *self.online.results.borrow_mut() else {
            return;
        };
        if !found.needs_extras {
            return;
        }
        found.needs_extras = false;
        let serial = self.online.serial.get();
        let q = self.online.query.borrow().clone();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let extra = gio::spawn_blocking(move || {
                api.search_metadata(&[("q", q), ("type", "all".into())])
            })
            .await;
            let Some(s) = weak.upgrade().filter(|s| s.online.serial.get() == serial) else {
                return;
            };
            if let Some(Ok(target)) = &mut *s.online.results.borrow_mut() {
                if let Ok(Ok(value)) = extra {
                    let parsed = parse(&value);
                    target.channels = parsed.channels;
                    target.lists = parsed.lists;
                } else {
                    target.needs_extras = true;
                }
            }
            s.page(false);
        });
    }
    fn results_page(self: &Rc<Self>, page: &gtk::Box, query: &str, found: &Results) {
        let tab = self.online.tab.get();
        let tabs = row(6);
        for (i, title) in [
            "Todo",
            "Canciones",
            "Artistas",
            "Álbumes",
            "Playlists",
            "Otros",
        ]
        .iter()
        .enumerate()
        {
            let b = ui::button(
                title,
                None,
                if tab == i {
                    ui::Variant::Primary
                } else {
                    ui::Variant::Subtle
                },
                ui::Size::Small,
            );
            b.add_css_class("search-tab");
            self.click(&b, move |s| {
                s.online.tab.set(i);
                if matches!(i, 2 | 4) {
                    s.extra_results();
                }
                s.page(true);
            });
            tabs.append(&b);
        }
        let refresh = ui::icon_button(Icon::RefreshCw, "Actualizar resultados");
        let q = query.to_owned();
        self.click(&refresh, move |s| s.search_online(q.clone()));
        tabs.append(&refresh);
        page.append(
            &gtk::ScrolledWindow::builder()
                .child(&tabs)
                .height_request(44)
                .hscrollbar_policy(PolicyType::Automatic)
                .vscrollbar_policy(PolicyType::Never)
                .build(),
        );
        let local = self.catalog.borrow().matches(query);
        let releases = self.releases(found);
        if matches!(tab, 0 | 2)
            && let Some(artist) = &found.artist
        {
            let header = row(16);
            header.add_css_class("search-artist");
            header.append(&self.catalog_picture(artist.portrait.as_deref(), 72, true));
            let info = column(4);
            info.set_valign(Align::Center);
            info.append(&label("ARTISTA", "quick-heading"));
            info.append(&text(&artist.name, "section-title"));
            header.append(&info);
            let albums = community::button("Discografía", Icon::Disc3);
            self.click(&albums, |s| {
                s.online.tab.set(3);
                s.page(true);
            });
            header.append(&albums);
            page.append(&header);
        }
        if tab <= 1 {
            let mut families = Vec::<Vec<&Shared>>::new();
            let mut seen = std::collections::HashMap::<String, usize>::new();
            for track in found.tracks.iter().filter(|t| found.primary(t)) {
                let key = found
                    .evidence
                    .get(&track.yt_id)
                    .map(|d| d.group.clone())
                    .filter(|k| !k.is_empty())
                    .unwrap_or_else(|| track.yt_id.clone());
                let i = *seen.entry(key).or_insert_with(|| {
                    families.push(Vec::new());
                    families.len() - 1
                });
                families[i].push(track);
            }
            if families.is_empty() {
                community::note(
                    page,
                    if found.tracks.is_empty() {
                        "Sin coincidencias en línea."
                    } else {
                        "No hay canciones individuales verificables. Las sesiones y recopilaciones están en Otros."
                    },
                );
            }
            let list = column(5);
            for (i, group) in families
                .iter()
                .take(if tab == 0 { 6 } else { 200 })
                .enumerate()
            {
                let best = i == 0 && tab == 0;
                let track = group[0];
                let evidence = found.evidence.get(&track.yt_id);
                if best {
                    list.append(&label(
                        if found.artist.is_some() {
                            "CANCIONES POPULARES"
                        } else if evidence.is_some_and(|e| e.score >= 48 && !e.warning) {
                            "MEJOR COINCIDENCIA"
                        } else {
                            "RESULTADOS EN LÍNEA"
                        },
                        "quick-heading",
                    ));
                } else if i == 1 && tab == 0 && found.artist.is_none() {
                    list.append(&label("Canciones", "shelf-title"));
                }
                list.append(&self.search_row(track, evidence, best));
                if group.len() > 1 {
                    let alternatives = column(4);
                    for other in group.iter().skip(1) {
                        alternatives.append(&self.search_row(
                            other,
                            found.evidence.get(&other.yt_id),
                            false,
                        ));
                    }
                    let expand = gtk::Expander::builder()
                        .label(format!("Otras versiones ({})", group.len() - 1))
                        .child(&alternatives)
                        .css_classes(["versions"])
                        .build();
                    list.append(&expand);
                }
            }
            page.append(&list);
            if found.next.is_some() || (tab == 0 && families.len() > 6) {
                let more = community::button(
                    if self.online.loading_more.get() {
                        "Buscando…"
                    } else {
                        "Ver más canciones"
                    },
                    Icon::Plus,
                );
                more.set_sensitive(!self.online.loading_more.get());
                more.set_halign(Align::Start);
                self.click(&more, move |s| {
                    if tab == 0 {
                        s.online.tab.set(1);
                        s.page(false);
                    } else {
                        s.next_results();
                    }
                });
                page.append(&more);
            }
        }
        if tab == 5 {
            let other = column(5);
            other.append(&label(
                "Sesiones, recopilaciones y otras coincidencias",
                "shelf-title",
            ));
            let mut count = 0;
            for track in found.tracks.iter().filter(|t| !found.primary(t)) {
                other.append(&self.search_row(track, found.evidence.get(&track.yt_id), false));
                count += 1;
            }
            let c = self.catalog.borrow();
            for &id in &local {
                if !ranking::local_song(&c.media[id]) {
                    let b = gtk::Button::builder()
                        .child(&self.track(id, 42))
                        .css_classes(["search-result"])
                        .build();
                    self.click(&b, move |s| s.play(vec![id], 0));
                    other.append(&b);
                    count += 1;
                }
            }
            if count == 0 {
                community::note(&other, "No hay otras coincidencias.");
            }
            page.append(&other);
        }
        if tab == 3 || (tab == 0 && found.artist.is_some()) {
            self.release_shelf(page, &releases, false);
            self.release_shelf(page, &releases, true);
        }
        if matches!(tab, 0 | 2 | 3) && !(tab == 0 && found.artist.is_some()) {
            let album = tab == 3;
            let mut entries = Vec::new();
            let mut seen = HashSet::new();
            let mut add = |name: &str, sub: &str, view: Option<View>| {
                if (album
                    && releases.iter().any(|r| {
                        model::fold(&r.title) == model::fold(name)
                            && model::fold(&r.artist) == model::fold(sub)
                    }))
                    || name.is_empty()
                    || name == "Sin álbum"
                    || !seen.insert((model::fold(name), model::fold(sub)))
                {
                    return;
                }
                entries.push((name.to_owned(), sub.to_owned(), view));
            };
            {
                let c = self.catalog.borrow();
                for id in &local {
                    let t = &c.media[*id];
                    if album {
                        add(
                            &t.album,
                            &t.artist,
                            Some(View::Album(t.artist.clone(), t.album.clone())),
                        );
                    } else {
                        add(&t.artist, "", Some(View::Artist(t.artist.clone())));
                    }
                }
            }
            if !album {
                for artist in &found.channels {
                    add(artist, "", None);
                }
            }
            for t in found.tracks.iter().filter(|t| found.primary(t)) {
                let artist = t.artist.as_deref().unwrap_or_default();
                if album {
                    if let Some(d) = found.evidence.get(&t.yt_id) {
                        add(&d.album, artist, None);
                    }
                } else {
                    add(artist, "", None);
                }
            }
            if !entries.is_empty() || (tab != 0 && !(album && !releases.is_empty())) {
                let box_ = column(4);
                box_.append(&label(
                    if album { "Álbumes" } else { "Artistas" },
                    "shelf-title",
                ));
                if entries.is_empty() {
                    community::note(&box_, "No hay coincidencias disponibles.");
                }
                for (title, sub, view) in entries.into_iter().take(if tab == 0 { 3 } else { 40 }) {
                    let b = gtk::Button::builder()
                        .child(&community::detail(
                            if album { Icon::Disc3 } else { Icon::User },
                            &title,
                            &sub,
                        ))
                        .build();
                    if let Some(view) = view {
                        self.link(&b, view);
                    } else {
                        let input = format!("{title} {sub}").trim().to_owned();
                        self.click(&b, move |s| s.submit_search(input.clone()));
                    }
                    box_.append(&b);
                }
                page.append(&box_);
            }
        }
        if tab == 4 || (tab == 0 && !found.lists.is_empty()) {
            let lists = column(4);
            lists.append(&label("Playlists", "shelf-title"));
            let mut count = 0;
            let c = self.catalog.borrow();
            for &id in c
                .list_ids()
                .iter()
                .filter(|id| model::fold(&c.lists[id].title).contains(&model::fold(query)))
            {
                let b = gtk::Button::builder()
                    .child(&community::detail(
                        Icon::ListMusic,
                        &c.lists[&id].title,
                        "En tu biblioteca",
                    ))
                    .build();
                self.link(&b, View::Playlist(id));
                lists.append(&b);
                count += 1;
            }
            for (title, id) in found.lists.iter().take(if tab == 0 { 3 } else { 8 }) {
                let link = format!("https://www.youtube.com/playlist?list={id}");
                let b = gtk::Button::builder()
                    .child(&community::detail(
                        Icon::ListMusic,
                        title,
                        "YouTube · Ver playlist",
                    ))
                    .build();
                self.click(&b, move |s| s.submit_search(link.clone()));
                lists.append(&b);
                count += 1;
            }
            if count == 0 {
                community::note(&lists, "No hay playlists para esta búsqueda.");
            }
            page.append(&lists);
        }
    }

    fn search_row(
        self: &Rc<Self>,
        track: &Shared,
        details: Option<&ranking::Evidence>,
        best: bool,
    ) -> gtk::Box {
        let line = row(10);
        line.add_css_class("search-result");
        if best {
            line.add_css_class("search-best");
        }
        let local = self.catalog.borrow().by_video(&track.yt_id);
        let button = gtk::Button::new();
        let main = row(12);
        let size = if best { 76 } else { 42 };
        if local.is_none()
            && let Some(url) = details.and_then(|d| d.cover.as_deref())
        {
            main.append(&self.catalog_picture(Some(url), size, false));
        } else {
            main.append(&self.search_picture(track, size));
        }
        let info = column(3);
        info.set_valign(Align::Center);
        let title = text(
            &track.title,
            if best { "shelf-title" } else { "track-title" },
        );
        info.append(&title);
        let caption = details
            .map(|e| e.caption(track))
            .unwrap_or_else(|| track.artist.clone().unwrap_or_default());
        info.append(&text(&caption, "secondary"));
        if best
            && let Some(e) = details
            && let Some(seconds) = e.reference
        {
            info.append(&text(
                &format!("Referencia: {} · {}", model::time(seconds), e.source),
                "reference-time",
            ));
        }
        if local.is_some() {
            info.append(&text("En tu biblioteca", "reference-time"));
        }
        main.append(&info);
        main.append(&label(
            &quick_search::duration(track.duration_seconds),
            "time",
        ));
        main.append(&Icon::Play.filled(15));
        button.set_child(Some(&main));
        button.set_hexpand(true);
        name(&button, &format!("Reproducir {} · {caption}", track.title));
        let song = track.clone();
        self.click(&button, move |s| s.listen_result(&song));
        line.append(&button);
        if let Some(id) = local {
            line.append(&self.song_menu(id, None));
        } else {
            for (action, icon) in [
                (After::Like, Icon::Heart),
                (After::Save, Icon::Plus),
                (After::Download, Icon::Download),
            ] {
                let b = ui::icon_button(icon, action.caption());
                let track = track.clone();
                self.click(&b, move |s| {
                    s.import_then(None, vec![track.clone()], None, action)
                });
                line.append(&b);
            }
        }
        let info = ui::icon_button(Icon::Info, "Detalles de la versión y reportes");
        let song = track.clone();
        let quality = details.cloned().unwrap_or_default();
        self.click(&info, move |s| {
            s.quality_dialog(song.clone(), quality.clone())
        });
        line.append(&info);
        line
    }

    fn next_results(self: &Rc<Self>) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let Some(next) = self
            .online
            .results
            .borrow()
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|f| f.next.clone())
        else {
            return;
        };
        if self.online.loading_more.replace(true) {
            return;
        }
        let serial = self.online.serial.get();
        let q = self.online.query.borrow().clone();
        let weak = Rc::downgrade(self);
        self.page(false);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                if let Some(token) = next.strip_prefix("music:") {
                    if let Ok(data) =
                        api.cortex::<Value>("music", serde_json::json!({"query":q,"next":token}))
                    {
                        return Ok(data);
                    }
                    let page = music::search(&api.api.http, &q, Some(token))?;
                    return Ok(
                        serde_json::json!({"music":page.items,"musicContinuation":page.next}),
                    );
                }
                api.get::<Value>(
                    "functions/v1/search-youtube",
                    &[
                        ("q", q),
                        ("type", "videos".into()),
                        ("music", "quick".into()),
                        ("max", "30".into()),
                        ("continuation", next),
                    ],
                )
            })
            .await;
            let Some(s) = weak.upgrade().filter(|s| s.online.serial.get() == serial) else {
                return;
            };
            s.online.loading_more.set(false);
            if let Ok(Ok(value)) = result {
                let more = parse(&value);
                if let Some(Ok(found)) = s.online.results.borrow_mut().as_mut() {
                    for track in more.tracks {
                        if !found.evidence.contains_key(&track.yt_id) {
                            found.tracks.push(track);
                        }
                    }
                    for (id, e) in more.evidence {
                        found.evidence.entry(id).or_insert(e);
                    }
                    found.next = more
                        .next
                        .filter(|v| Some(v) != found.next.as_ref() && found.tracks.len() < 200);
                    ranking::rank(
                        &s.online.query.borrow(),
                        &mut found.tracks,
                        &mut found.evidence,
                        &found.references,
                    );
                    s.personalize(found);
                }
            } else {
                s.notify("No se pudieron cargar más canciones.");
            }
            if matches!(*s.view.borrow(), View::Search(_)) {
                s.page(false);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Private GTK display, mock responses and synthetic library"]
    fn isolated_search() {
        use super::super::community::capture;
        use serde_json::json;
        assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
        gtk::init().unwrap();
        let _fonts = assets::Fonts::load().unwrap();
        theme::install().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("RITMIQ_SEARCH_CAPTURES").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        let owner = uuid::Uuid::new_v4();
        let api = Session::fixture(owner);
        let s = Shell::local();
        s.cloud
            .store
            .replace(Some(store::Store::open(tmp.path().into()).unwrap()));
        s.cloud.session.replace(Some(api));
        s.save_option(&format!("search-auto:{owner}"), "off");
        s.catalog.replace(Catalog::default());
        s.account();
        s.view.replace(View::Home);
        s.show_page();
        s.root.set_size_request(1280, 800);
        let w = gtk::Window::builder()
            .decorated(false)
            .child(&s.root)
            .build();
        w.present();
        capture::settle(&s.root);
        let query = "Atlas Sur";
        s.remember_query("Luz Polar");
        s.search.grab_focus();
        s.search.set_text(query);
        let mut sample = parse(&json!({
            "known":[{"ytId":"demo0000000","title":"Horizonte","artist":"Atlas Sur","durationSeconds":227}],
            "music":[{"id":"demo0000001","title":"Horizonte","uploader":"Atlas Sur","musicTrack":true,"duration":188,"album":"Costa fría"}],
            "videos":[{"id":"demo0000000","title":"Horizonte","uploader":"Atlas Sur","rawTitle":"Horizonte (Official Music Video)","duration":227},
            {"id":"demo0000002","title":"Horizonte (Live)","uploader":"Atlas Sur","duration":301},
            {"id":"demo0000003","title":"Destino","uploader":"Atlas Sur","duration":242,"rawUploader":"Atlas Sur - Topic"},
            {"id":"demo0000004","title":"Destino (Remix)","uploader":"Atlas Sur","duration":246}],
            "references":[{"title":"Horizonte","artist":"Atlas Sur","album":"Costa fría","seconds":187,"source":"Prueba"}],
            "channels":[{"title":"Atlas Sur"}],"playlists":[{"id":"PL000000000000","title":"Selección"}]
        }));
        ranking::rank(
            query,
            &mut sample.tracks,
            &mut sample.evidence,
            &sample.references,
        );
        assert_eq!(sample.tracks[0].yt_id, "demo0000001");
        let db = s.cloud.store.borrow();
        let store = db.as_ref().unwrap();
        store
            .save_search(
                &owner.to_string(),
                &cache_key(query),
                &serde_json::to_string(&sample).unwrap(),
            )
            .unwrap();
        assert!(store.read_search("local", &cache_key(query)).is_none());
        drop(db);
        s.restore_search(query);
        s.show_quick();
        capture::settle(&s.root);
        assert!(s.quick.visible());
        assert!(s.quick_key(gdk::Key::Down));
        capture::settle(&s.root);
        capture::snapshot(&s.root, out.join("quick.png")).unwrap();
        s.submit_search(query.to_owned());
        capture::settle(&s.root);
        assert!(!s.quick.visible());
        for (i, key) in ["all", "songs", "artists", "albums", "lists", "other"]
            .into_iter()
            .enumerate()
        {
            s.online.tab.set(i);
            s.page(true);
            capture::settle(&s.root);
            capture::snapshot(&s.root, out.join(format!("{key}.png"))).unwrap();
            if i == 0 {
                fn expand(widget: &gtk::Widget) -> bool {
                    if let Some(expander) = widget.downcast_ref::<gtk::Expander>() {
                        expander.set_expanded(true);
                        return true;
                    }
                    let mut child = widget.first_child();
                    while let Some(c) = child {
                        if expand(&c) {
                            return true;
                        }
                        child = c.next_sibling();
                    }
                    false
                }
                assert!(expand(s.main.upcast_ref()));
                capture::settle(&s.root);
                capture::snapshot(&s.root, out.join("versions.png")).unwrap();
            }
        }
        let album = music::Release {
            id: "MPREdemo12345".into(),
            title: "Costa fría".into(),
            artist: query.into(),
            year: "2024".into(),
            single: false,
            cover: None,
        };
        let single = music::Release {
            id: "MPREdemo12346".into(),
            title: "Destino".into(),
            single: true,
            ..album.clone()
        };
        sample.artist = Some(music::Artist {
            id: "UC0123456789".into(),
            name: query.into(),
            albums: vec![
                album.clone(),
                music::Release {
                    title: "Marea".into(),
                    year: "2022".into(),
                    id: "MPREdemo12347".into(),
                    ..album.clone()
                },
                music::Release {
                    title: "Punto de partida".into(),
                    year: "2020".into(),
                    id: "MPREdemo12348".into(),
                    ..album.clone()
                },
                single,
            ],
            ..Default::default()
        });
        s.online.results.replace(Some(Ok(sample)));
        s.online.tab.set(0);
        s.page(true);
        capture::settle(&s.root);
        capture::snapshot(&s.root, out.join("artist-hits.png")).unwrap();
        s.online.tab.set(3);
        s.page(true);
        capture::settle(&s.root);
        capture::snapshot(&s.root, out.join("discography.png")).unwrap();
        let playlist = json!([{"id":"demo0000001","uploader":query,"musicTrack":true,"title":"Horizonte","duration":188},
            {"id":"demo0000003","title":"Destino","uploader":query,"musicTrack":true,"duration":242}]);
        s.cloud
            .store
            .borrow()
            .as_ref()
            .unwrap()
            .save_search(
                &s.owner(),
                "release-v1:MPREdemo12345",
                &playlist.to_string(),
            )
            .unwrap();
        s.navigate(View::MusicAlbum {
            artist: query.into(),
            title: album.title,
            id: album.id,
        });
        capture::settle(&s.root);
        capture::settle(&s.root);
        capture::snapshot(&s.root, out.join("album-tracks.png")).unwrap();
        s.back();
        assert_eq!(s.online.tab.get(), 3);
        s.reflow(940, 720, false);
        for i in 0..6 {
            s.online.tab.set(i);
            s.page(true);
            assert!(
                s.main
                    .child()
                    .unwrap()
                    .measure(gtk::Orientation::Horizontal, -1)
                    .0
                    <= s.layout.get().center
            );
        }
        s.clear_search_cache();
        assert!(!s.has_search(query));
        w.destroy();
    }
    #[test]
    #[ignore = "YouTube Music catalogue, no session and no audio requests"]
    fn live_artist_ranking() {
        let http = remote::client().unwrap();
        let query = "Cigarettes After Sex";
        let page = music::search(&http, query, None).unwrap();
        let (id, name) = music::exact_artist(query, &page.items).unwrap();
        let mut results = parse(&serde_json::json!({"music":page.items,"videos":[
            {"id":"demo0000001","title":"Cry (Full Album)","uploader":query,"duration":2421},
            {"id":"demo0000002","title":"Cigarettes After Sex late night playlist","uploader":query,"duration":3350}]}));
        let (artist, tracks) = music::discography(
            &http,
            music::Artist {
                id,
                name,
                ..Default::default()
            },
        )
        .unwrap();
        results.add_artist(query, artist, tracks);
        let primary = results
            .tracks
            .iter()
            .filter(|t| results.primary(t))
            .collect::<Vec<_>>();
        assert!(primary.len() >= 10);
        assert!(
            primary
                .iter()
                .all(|t| t.duration_seconds.is_some_and(|s| s < 900))
        );
        assert!(primary.iter().all(|t| t.artist.as_deref() == Some(query)));
        for title in ["Apocalypse", "Cry", "K.", "Sunsetz"] {
            assert!(primary.iter().any(|t| t.title == title), "{title}");
        }
        println!(
            "{} pistas del grupo; {} resultados separados",
            primary.len(),
            results.tracks.len() - primary.len()
        );
    }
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
        assert_eq!(best_match(&original, choices).unwrap().yt_id, "demo0000002");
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
        let found = api.lookup("Autor", true).unwrap();
        assert_eq!(found.tracks.len(), 2);
        assert_eq!(found.tracks[0].title, "A");
        assert_eq!(found.tracks[1].duration_seconds, Some(13));
        assert_eq!(found.channels, ["Autor"]);
        assert!(server.join().unwrap()[0].0.contains("type=all"));
    }
}
