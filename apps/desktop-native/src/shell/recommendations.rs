use super::{social::Shared, *};
use gtk::gio;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

type Key = (&'static str, String);
enum Entry {
    Pending(Vec<glib::WeakRef<gtk::Box>>),
    Ready(Instant, Value),
}
#[derive(Default)]
pub(super) struct Suggestions(RefCell<HashMap<Key, Entry>>);
impl Suggestions {
    pub fn reset(&self) {
        self.0.borrow_mut().clear();
    }
}

fn ordered(payload: &Value, hour: i32) -> Vec<Shared> {
    let mut results = Vec::new();
    for (index, v) in payload["tracks"]
        .as_array()
        .into_iter()
        .flatten()
        .take(16)
        .enumerate()
    {
        let Some(t) = search::item(v) else { continue };
        let mut rank = index as i32 * 2;
        if !(12..18).contains(&hour) {
            for tag in v["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let energetic = match tag.trim().to_lowercase().as_str() {
                    "dance" | "house" | "pop" | "rock" | "disco" | "metal" | "punk"
                    | "reggaeton" | "edm" | "hip hop" | "electronic" | "techno" => true,
                    "ambient" | "chill" | "chillout" | "lofi" | "lo-fi" | "acoustic" | "jazz"
                    | "classical" | "piano" | "soul" | "folk" | "sleep" | "soundtrack"
                    | "instrumental" | "r&b" => false,
                    _ => continue,
                };
                rank += if energetic == (6..12).contains(&hour) {
                    -2
                } else {
                    1
                };
            }
        }
        results.push((rank, t));
    }
    results.sort_by_key(|r| r.0);
    results.into_iter().map(|r| r.1).collect()
}

impl Shell {
    pub(super) fn home_mixes(self: &Rc<Self>, page: &gtk::Box, seed: Option<usize>) {
        let artists = self.monthly_artists();
        let Some((artist, _)) = artists.first() else {
            return;
        };
        if let Some(id) = seed {
            let c = self.catalog.borrow();
            let t = &c.media[id];
            self.suggestion(page, ("mix-by-track", format!("{}::{}", t.artist, t.title)));
        }
        self.suggestion(page, ("similar-artist", artist.clone()));
        self.suggestion(page, ("auto-genre-mix", String::new()));
        if artists.len() > 1 {
            self.suggestion(page, ("discover", String::new()));
        }
        let cards = row(12);
        for (name, plays) in artists {
            let Some(id) = self.catalog.borrow().artist_tracks(&name).first().copied() else {
                continue;
            };
            let card = column(5);
            let photo = self.artist_picture(id);
            photo.set_size_request(116, 116);
            photo.set_overflow(gtk::Overflow::Hidden);
            photo.add_css_class("avatar");
            let wrap = gtk::Overlay::builder()
                .width_request(116)
                .height_request(116)
                .overflow(gtk::Overflow::Hidden)
                .css_classes(["round-artist"])
                .build();
            wrap.set_child(Some(&self.cloud_cover(id, 116)));
            wrap.add_overlay(&photo);
            card.append(&wrap);
            card.append(&text(&name, "card-title"));
            card.append(&text(&format!("{plays} escuchas"), "card-artist"));
            let b = gtk::Button::builder()
                .child(&card)
                .css_classes(["music-card"])
                .build();
            self.link(&b, View::Artist(name));
            cards.append(&b);
        }
        if cards.first_child().is_some() {
            let section = column(10);
            section.append(&label("Tus artistas", "shelf-title"));
            section.append(&horizontal(&cards, 195));
            page.append(&section);
        }
    }

    pub(super) fn artist_info(self: &Rc<Self>, page: &gtk::Box, artist: &str) {
        self.suggestion(page, ("artist", artist.to_owned()));
    }

    fn suggestion(self: &Rc<Self>, page: &gtk::Box, key: Key) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        if cfg!(test) && api.realtime_url().is_err() {
            return;
        }
        let slot = column(10);
        slot.set_visible(false);
        page.append(&slot);
        let mut cache = self.suggestions.0.borrow_mut();
        match cache.get_mut(&key) {
            Some(Entry::Pending(slots)) => {
                slots.retain(|w| w.upgrade().is_some());
                slots.push(slot.downgrade());
                return;
            }
            Some(Entry::Ready(at, data))
                if at.elapsed() < Duration::from_secs(if data.is_null() { 60 } else { 1800 }) =>
            {
                self.draw_suggestion(&slot, &key, data);
                return;
            }
            _ => {}
        }
        if cache.len() >= 32 {
            cache.retain(|_, v| matches!(v, Entry::Pending(_)));
        }
        cache.insert(key.clone(), Entry::Pending(vec![slot.downgrade()]));
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let (kind, seed) = key.clone();
            let payload = gio::spawn_blocking(move || {
                if kind == "artist" {
                    api.get::<Value>("functions/v1/artist-detail", &[("name", seed)])
                } else {
                    if let Ok(data) = api.cortex::<Value>(
                        "recommendations",
                        serde_json::json!({"kind":kind,"seed":seed}),
                    ) && data["tracks"].as_array().is_some_and(|t| !t.is_empty())
                    {
                        return Ok(data);
                    }
                    if remote::Session::private_history() {
                        return Ok(Value::Null);
                    }
                    api.get::<Value>(
                        "functions/v1/recommendations",
                        &[("kind", kind.into()), ("seed", seed)],
                    )
                }
            })
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
            let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) else {
                return;
            };
            let Some(Entry::Pending(slots)) = s.suggestions.0.borrow_mut().remove(&key) else {
                return;
            };
            for slot in slots.into_iter().filter_map(|w| w.upgrade()) {
                s.draw_suggestion(&slot, &key, &payload);
            }
            s.suggestions
                .0
                .borrow_mut()
                .insert(key, Entry::Ready(Instant::now(), payload));
        });
    }
    fn draw_suggestion(self: &Rc<Self>, slot: &gtk::Box, (kind, seed): &Key, payload: &Value) {
        if *kind == "artist" {
            if let Some(n) = payload["listeners"].as_u64() {
                slot.append(&text(&format!("{n} oyentes · Last.fm"), "secondary"));
            }
            if let Some(bio) = payload["bio"].as_str().filter(|s| !s.is_empty()) {
                let line = label(bio, "secondary");
                line.set_wrap(true);
                line.set_lines(5);
                line.set_ellipsize(pango::EllipsizeMode::End);
                line.set_max_width_chars(65);
                slot.append(&line);
            }
            slot.set_visible(slot.first_child().is_some());
            return;
        }
        let hour = glib::DateTime::now(&self.profile_zone()).map_or(12, |d| d.hour());
        let tracks = ordered(
            payload,
            if matches!(*kind, "discover" | "auto-genre-mix") {
                hour
            } else {
                12
            },
        );
        if tracks.is_empty() {
            return;
        }
        let title = match *kind {
            "mix-by-track" => format!(
                "Porque escuchaste {}",
                seed.split_once("::").map_or(seed.as_str(), |s| s.1)
            ),
            "similar-artist" => format!("Mix de {seed}"),
            "auto-genre-mix" => format!(
                "Mix de {}",
                payload["seed"].as_str().unwrap_or("tu género favorito")
            ),
            _ => "Descubre música nueva".into(),
        };
        let header = row(12);
        header.append(&text(&title, "shelf-title"));
        let save = community::button("Guardar mix", Icon::Plus);
        let all = tracks.clone();
        self.click(&save, move |s| {
            s.confirm_import(None, all.clone(), Some(title.clone()), false)
        });
        header.append(&save);
        slot.append(&header);
        let cards = row(12);
        for track in tracks {
            let card = column(4);
            let picture = Icon::Music.image(32);
            picture.set_size_request(132, 132);
            picture.add_css_class("cover");
            picture.set_overflow(gtk::Overflow::Hidden);
            let request = art::Request::thumbnail(track.yt_id.clone());
            let weak = Rc::downgrade(self);
            picture.connect_map(move |img| {
                if let Some(s) = weak.upgrade()
                    && let Some(api) = s.cloud.session.borrow().as_ref()
                {
                    s.cloud.art.borrow().bind(api, &request, img);
                }
            });
            picture.connect_paintable_notify(|img| img.set_pixel_size(132));
            card.append(&picture);
            card.append(&text(&track.title, "card-title"));
            card.append(&text(track.artist.as_deref().unwrap_or(""), "card-artist"));
            let b = gtk::Button::builder()
                .child(&card)
                .width_request(150)
                .css_classes(["music-card"])
                .build();
            name(&b, &track.title);
            self.click(&b, move |s| {
                let id = s.catalog.borrow().by_video(&track.yt_id);
                if let Some(id) = id {
                    s.play(vec![id], 0);
                } else {
                    s.confirm_import(None, vec![track.clone()], None, true);
                }
            });
            cards.append(&b);
        }
        slot.append(&horizontal(&cards, 211));
        slot.set_visible(true);
    }
}
fn horizontal(cards: &gtk::Box, height: i32) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(cards)
        .vscrollbar_policy(PolicyType::Never)
        .hscrollbar_policy(PolicyType::Automatic)
        .height_request(height)
        .build()
}

#[test]
fn mood_preserves_untagged_order_and_adjusts_morning_and_night() {
    let v = serde_json::json!({"tracks":[{"ytId":"demo0000000","title":"A","tags":["chill"]},{"ytId":"demo0000001","title":"B","tags":["rock"]}]});
    assert_eq!(ordered(&v, 7)[0].title, "B");
    assert_eq!(ordered(&v, 12)[0].title, "A");
    assert_eq!(ordered(&v, 23)[0].title, "A");
}
