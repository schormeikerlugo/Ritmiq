//! Only the metadata lookup is authenticated. Image requests never carry a bearer.
mod cache;
use super::{
    catalog::Catalog,
    cortex,
    remote::{CORTEX, Session},
    sync::valid_video,
};
use gtk::{gdk, gio, glib, prelude::*};
use reqwest::blocking::Client;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    io::Read,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

enum ImageRef {
    Offline,
    Icon(glib::WeakRef<gtk::Image>),
    Hero(glib::WeakRef<gtk::Picture>),
}
impl ImageRef {
    fn size(&self) -> i32 {
        match self {
            Self::Offline => 320,
            Self::Hero(_) => 640,
            Self::Icon(i) => match i.upgrade().map_or(0, |i| i.width_request()) {
                1..=56 => 96,
                57..=170 => 320,
                _ => 640,
            },
        }
    }
    fn alive(&self) -> bool {
        match self {
            Self::Offline => true,
            Self::Icon(i) => i.upgrade().is_some(),
            Self::Hero(p) => p.upgrade().is_some(),
        }
    }
    fn show(&self, texture: &gdk::Texture) {
        match self {
            Self::Offline => {}
            Self::Icon(i) => {
                if let Some(i) = i.upgrade() {
                    i.set_paintable(Some(texture));
                    i.add_css_class("loaded");
                }
            }
            Self::Hero(p) => {
                if let Some(p) = p.upgrade() {
                    p.set_paintable(Some(texture));
                    p.add_css_class("loaded");
                }
            }
        }
    }
}

fn storage(base: &str, raw: &str, bucket: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    let base = reqwest::Url::parse(base).ok()?;
    (url.scheme() == "https"
        && url.origin() == base.origin()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url
            .path()
            .starts_with(&format!("/storage/v1/object/public/{bucket}/")))
    .then(|| url.to_string())
}

// Never pass an arbitrary URL from a shared playlist to the HTTP client.
fn cdn(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && (host.ends_with(".mzstatic.com")
            || host.ends_with(".deezer.com")
            || host.ends_with(".dzcdn.net")
            || matches!(host, "i.scdn.co" | "lastfm.freetls.fastly.net")))
    .then(|| url.to_string())
}

pub(super) fn public_picture(base: &str, raw: &str, bucket: &str) -> Option<String> {
    storage(base, raw, bucket).or_else(|| {
        if bucket == "playlist-covers" {
            cdn(raw)
        } else {
            None
        }
    })
}

#[derive(Clone, serde::Deserialize)]
struct Match {
    yt_id: String,
    status: String,
    cover_url: Option<String>,
    cover_small_url: Option<String>,
    artist_image_url: Option<String>,
    matched_title: Option<String>,
    matched_artist: Option<String>,
}

#[derive(Clone)]
pub(super) struct Request {
    yt: String,
    custom: Option<String>,
    edited: Option<(String, String)>,
    artist: bool,
    pinned: bool,
}

impl Request {
    pub fn thumbnail(yt: String) -> Self {
        Self {
            yt,
            custom: None,
            edited: None,
            artist: false,
            pinned: false,
        }
    }
    pub fn track(catalog: &Catalog, id: usize) -> Option<Self> {
        let track = catalog.cloud.tracks.get(&id)?;
        let item = catalog.media.get(id)?;
        let yt = track.yt.as_ref().filter(|s| valid_video(s))?.clone();
        Some(Self {
            yt,
            custom: track.cover_url.as_deref().and_then(|raw| {
                cdn(raw).or_else(|| {
                    let url = reqwest::Url::parse(raw).ok()?;
                    (track.metadata_edited
                        && url.scheme() == "https"
                        && url.host_str() == Some("i.ytimg.com")
                        && url.port().is_none()
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.path().starts_with("/vi/"))
                    .then(|| url.to_string())
                })
            }),
            edited: track
                .metadata_edited
                .then(|| (item.title.to_lowercase(), item.artist.to_lowercase())),
            artist: false,
            pinned: catalog.downloaded.contains(&id),
        })
    }

    fn key(&self) -> String {
        cache::digest(
            format!(
                "{}:{}:{:?}:{:?}",
                self.artist, self.yt, self.custom, self.edited
            )
            .as_bytes(),
        )
    }

    fn sources(&self, lan: bool, entry: Option<&Match>) -> Vec<String> {
        let mut urls = Vec::new();
        let yt = &self.yt;
        if self.artist {
            if lan {
                urls.push(format!("{}/art/artist/{yt}", cortex::HOME));
            }
            urls.extend(
                entry
                    .and_then(|m| m.artist_image_url.as_deref())
                    .and_then(cdn),
            );
            if urls.is_empty() {
                urls.push(format!("{CORTEX}/art/artist/{yt}"));
            }
            return urls;
        }
        urls.extend(self.custom.clone());
        if lan && self.edited.is_none() {
            urls.push(format!("{}/art/track/{yt}?s=300", cortex::HOME));
        }
        if let Some(m) = entry
            && m.status == "found"
            && self.edited.as_ref().is_none_or(|(title, artist)| {
                m.matched_title
                    .as_ref()
                    .is_some_and(|s| s.to_lowercase() == *title)
                    && m.matched_artist
                        .as_ref()
                        .is_some_and(|s| s.to_lowercase() == *artist)
            })
        {
            for url in [m.cover_small_url.as_deref(), m.cover_url.as_deref()]
                .into_iter()
                .flatten()
                .filter_map(cdn)
            {
                if !urls.contains(&url) {
                    urls.push(url);
                }
            }
        }
        if urls.is_empty() && self.edited.is_none() && entry.is_none() {
            urls.push(format!("{CORTEX}/art/track/{yt}?s=300"));
        }
        urls.push(format!("https://i.ytimg.com/vi/{yt}/hqdefault.jpg"));
        urls
    }
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Sources {
    key: String,
    side: i32,
}
enum Load {
    Web {
        client: Client,
        urls: Vec<String>,
        kind: &'static str,
        pin: bool,
    },
    Embedded(std::path::PathBuf),
}
impl Load {
    fn read(self, key: &Sources, disk: &cache::Disk, generation: u64) -> Option<Pixels> {
        let pixels = match self {
            Self::Web {
                client,
                urls,
                kind,
                pin,
            } => {
                let alias = urls
                    .iter()
                    .find(|url| cdn(url).is_some())
                    .map(|url| cache::digest(url.as_bytes()));
                let _guard = disk.gate(alias.as_deref().unwrap_or(&key.key));
                let state = disk.states(std::slice::from_ref(&key.key))[0];
                if state == cache::State::Fresh
                    && let Some(data) = disk.load(&key.key, key.side)
                {
                    return Some(data);
                }
                if let Some(alias) = alias.as_deref() {
                    disk.link(&key.key, alias, pin, generation);
                    if disk.states(std::slice::from_ref(&key.key))[0] == cache::State::Fresh
                        && let Some(data) = disk.load(&key.key, key.side)
                    {
                        return Some(data);
                    }
                }
                let Some((source, pixels)) = urls
                    .iter()
                    .find_map(|url| download(&client, url).map(|p| (url, p)))
                else {
                    return disk.load(&key.key, key.side);
                };
                let fallback = source.starts_with("https://i.ytimg.com/");
                if fallback
                    && state == cache::State::Stale
                    && let Some(data) = disk.load(&key.key, key.side)
                {
                    return Some(data);
                }
                let alias = alias.as_deref().filter(|_| {
                    !fallback && (source.starts_with(cortex::HOME) || cdn(source).is_some())
                });
                disk.store(
                    cache::Entry {
                        key: &key.key,
                        alias,
                        pin,
                        category: kind,
                        ttl: if fallback { 86400 } else { 90 * 86400 },
                    },
                    &pixels,
                    generation,
                );
                pixels
            }
            Self::Embedded(path) => {
                use lofty::{prelude::*, probe::Probe};
                let meta = path.symlink_metadata().ok()?;
                if !meta.is_file() {
                    return None;
                }
                let name = cache::digest(
                    format!("{}:{:?}:{}", key.key, meta.modified().ok()?, meta.len()).as_bytes(),
                );
                if let Some(pixels) = disk.load(&name, key.side) {
                    return Some(pixels);
                }
                let file = Probe::open(path).ok()?.read().ok()?;
                let tag = file.primary_tag().or_else(|| file.first_tag())?;
                let image = tag.pictures().first()?.data();
                if image.len() > 2_097_152
                    || !(image.starts_with(&[0xff, 0xd8])
                        || image.starts_with(b"\x89PNG\r\n\x1a\n")
                        || image.get(8..12) == Some(b"WEBP"))
                {
                    return None;
                }
                let pixels = decode_at(image.to_vec(), 640)?;
                disk.store(
                    cache::Entry {
                        key: &name,
                        alias: None,
                        pin: false,
                        category: "Portadas",
                        ttl: 30 * 86400,
                    },
                    &pixels,
                    generation,
                );
                pixels
            }
        };
        if pixels.0 <= key.side {
            return Some(pixels);
        }
        let (w, h, stride, bytes) = pixels;
        let full = gtk::gdk_pixbuf::Pixbuf::from_bytes(
            &bytes,
            gtk::gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            w,
            h,
            stride as i32,
        );
        let scaled =
            full.scale_simple(key.side, key.side, gtk::gdk_pixbuf::InterpType::Bilinear)?;
        Some((
            key.side,
            key.side,
            scaled.rowstride() as usize,
            scaled.read_pixel_bytes(),
        ))
    }
}
type Pixels = (i32, i32, usize, glib::Bytes);

fn download(client: &Client, url: &str) -> Option<Pixels> {
    let r = client
        .get(url)
        .timeout(Duration::from_secs(5))
        .send()
        .ok()?;
    if r.status() != 200
        || !matches!(
            r.headers()
                .get("content-type")?
                .to_str()
                .ok()?
                .split(';')
                .next()?,
            "image/jpeg" | "image/png" | "image/webp"
        )
    {
        return None;
    }
    let mut data = Vec::new();
    r.take(2_097_153).read_to_end(&mut data).ok()?;
    if data.len() > 2_097_152
        || !(data.starts_with(&[0xff, 0xd8])
            || data.starts_with(b"\x89PNG\r\n\x1a\n")
            || (data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP")))
    {
        return None;
    }
    decode_at(
        data,
        if url.contains("/public/avatars/") {
            96
        } else {
            640
        },
    )
}

fn decode(data: Vec<u8>) -> Option<Pixels> {
    decode_at(data, 300)
}
fn decode_at(data: Vec<u8>, side: i32) -> Option<Pixels> {
    let input = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(data));
    let pix = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &input,
        side,
        side,
        true,
        gio::Cancellable::NONE,
    )
    .ok()?;
    square_pixels(&pix)
}

pub(super) fn prepare_upload(data: Vec<u8>) -> Option<(Vec<u8>, Vec<u8>)> {
    if data.len() > 2_097_152
        || !(data.starts_with(&[0xff, 0xd8])
            || data.starts_with(b"\x89PNG\r\n\x1a\n")
            || (data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP")))
    {
        return None;
    }
    let (w, h, stride, bytes) = decode(data)?;
    let pix = gtk::gdk_pixbuf::Pixbuf::from_bytes(
        &bytes,
        gtk::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        w,
        h,
        stride as i32,
    );
    let small = pix.scale_simple(96, 96, gtk::gdk_pixbuf::InterpType::Bilinear)?;
    Some((
        pix.save_to_bufferv("png", &[]).ok()?,
        small.save_to_bufferv("png", &[]).ok()?,
    ))
}

fn square_pixels(raw: &gtk::gdk_pixbuf::Pixbuf) -> Option<Pixels> {
    // GTK's pixel buffer keeps EXIF separately. A MemoryTexture would lose
    // that information, so orient the pixels before computing the crop.
    let pix = raw.apply_embedded_orientation()?;
    // Cover-fit landscape thumbnails and portraits instead of letterboxing them.
    let size = pix.width().min(pix.height());
    let crop = pix.new_subpixbuf(
        (pix.width() - size) / 2,
        (pix.height() - size) / 2,
        size,
        size,
    );
    let pix = if !crop.has_alpha() {
        crop.add_alpha(false, 0, 0, 0).ok()?
    } else if size == pix.width() {
        crop
    } else {
        // A subpixbuf can keep the stride of its wider parent, with a short
        // last row. Pack it before handing the pixel bytes to GDK.
        let packed = gtk::gdk_pixbuf::Pixbuf::new(crop.colorspace(), true, 8, size, size)?;
        crop.copy_area(0, 0, size, size, &packed, 0, 0);
        packed
    };
    Some((size, size, pix.rowstride() as usize, pix.read_pixel_bytes()))
}

type Task = (Sources, Load, Option<(Session, Request)>);
#[derive(Default)]
pub(super) struct Artwork {
    disk: Arc<cache::Disk>,
    revision: Cell<u64>,
    warming: Cell<bool>,
    pending: RefCell<VecDeque<(Request, ImageRef)>>,
    resolving: Cell<bool>,
    lan: Cell<Option<(Instant, bool)>>,
    matches: RefCell<HashMap<String, Option<Match>>>,
    waiting: RefCell<HashMap<Sources, Vec<ImageRef>>>,
    tasks: RefCell<VecDeque<Task>>,
    missing: RefCell<HashMap<Sources, Instant>>,
    ready: RefCell<HashMap<Sources, gdk::Texture>>,
    workers: Cell<usize>,
}

impl Artwork {
    pub fn profile(owner: &str) -> Self {
        Self {
            disk: Arc::new(cache::Disk::new(cache::profile(owner))),
            ..Self::default()
        }
    }
    pub async fn storage(&self, clear: bool, optimize: bool) -> Option<String> {
        let disk = self.disk.clone();
        let result = gio::spawn_blocking(move || disk.manage(clear, optimize))
            .await
            .ok()
            .flatten();
        if clear {
            self.clear();
        }
        result
    }
    pub fn clear(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
        self.warming.set(false);
        self.pending.borrow_mut().clear();
        self.tasks.borrow_mut().clear();
        self.waiting.borrow_mut().clear();
        self.ready.borrow_mut().clear();
        self.missing.borrow_mut().clear();
        self.matches.borrow_mut().clear();
        self.lan.take();
    }
    pub fn bind(self: &Rc<Self>, session: &Session, request: &Request, image: &gtk::Image) {
        self.resolve(session, request.clone(), ImageRef::Icon(image.downgrade()));
    }
    fn resolve(self: &Rc<Self>, session: &Session, request: Request, image: ImageRef) {
        let key = Sources {
            key: request.key(),
            side: image.size(),
        };
        if let Some(texture) = self.ready.borrow().get(&key) {
            image.show(texture);
            return;
        }
        self.pending.borrow_mut().push_back((request, image));
        if self.resolving.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        let session = session.clone();
        glib::spawn_future_local(async move {
            while let Some(art) = weak.upgrade() {
                let batch: Vec<_> = {
                    let mut pending = art.pending.borrow_mut();
                    pending.retain(|(_, img)| img.alive());
                    let n = pending.len().min(100);
                    pending.drain(..n).collect()
                };
                if batch.is_empty() {
                    art.resolving.set(false);
                    break;
                }
                // Look up stable identities before probing the LAN or Supabase.
                // A cached cover must be usable without either service.
                let keys: Vec<_> = batch.iter().map(|(r, _)| r.key()).collect();
                let revision = art.revision.get();
                let disk = art.disk.clone();
                let states = gio::spawn_blocking(move || disk.states(&keys))
                    .await
                    .unwrap_or_default();
                let mut missing = Vec::new();
                if art.revision.get() != revision {
                    continue;
                }
                for (i, (request, image)) in batch.into_iter().enumerate() {
                    if !image.alive() {
                        continue;
                    }
                    if states.get(i) == Some(&cache::State::Fresh) {
                        if matches!(image, ImageRef::Offline) {
                            continue;
                        }
                        let key = request.key();
                        art.enqueue(
                            Load::Web {
                                client: session.api.http.clone(),
                                urls: vec![],
                                kind: "Portadas",
                                pin: request.pinned,
                            },
                            key,
                            image,
                            Some((session.clone(), request)),
                        );
                    } else {
                        if states.get(i) == Some(&cache::State::Stale) {
                            let disk = art.disk.clone();
                            let key = request.key();
                            let side = image.size();
                            if let Ok(Some((w, h, stride, bytes))) =
                                gio::spawn_blocking(move || disk.load(&key, side)).await
                            {
                                let texture = gdk::MemoryTexture::new(
                                    w,
                                    h,
                                    gdk::MemoryFormat::R8g8b8a8,
                                    &bytes,
                                    stride,
                                );
                                image.show(texture.upcast_ref());
                            }
                        }
                        missing.push((request, image));
                    }
                }
                let batch = missing;
                if batch.is_empty() {
                    continue;
                }
                let mut ids: Vec<_> = batch
                    .iter()
                    .map(|(r, _)| r.yt.clone())
                    .filter(|id| !art.matches.borrow().contains_key(id))
                    .collect();
                ids.sort_unstable();
                ids.dedup();
                let lan = art
                    .lan
                    .get()
                    .filter(|(at, _)| at.elapsed() < Duration::from_secs(60));
                drop(art);
                let probe = (lan.is_none() && !session.route.https_only()).then(|| {
                    let http = session.api.http.clone();
                    gio::spawn_blocking(move || cortex::available(&http))
                });
                if !ids.is_empty() {
                    let api = session.clone();
                    let filter = format!("in.({})", ids.join(","));
                    let body = serde_json::json!({"ids":ids});
                    let result = gio::spawn_blocking(move || {
                        api.cortex::<Vec<Match>>("art", body)
                            .or_else(|_| api.track_art::<Vec<Match>>(&filter))
                    })
                    .await;
                    if let Ok(Ok(rows)) = result
                        && let Some(art) = weak.upgrade()
                    {
                        let mut known = art.matches.borrow_mut();
                        if known.len() > 2048 {
                            known.clear();
                        }
                        for id in ids {
                            known.insert(id, None);
                        }
                        for row in rows {
                            known.insert(row.yt_id.clone(), Some(row));
                        }
                    }
                }
                let local = match probe {
                    Some(probe) => probe.await.unwrap_or(false),
                    None => lan.is_some_and(|(_, ok)| ok),
                };
                let Some(art) = weak.upgrade() else { return };
                if art.revision.get() != revision {
                    continue;
                }
                if lan.is_none() {
                    art.lan.set(Some((Instant::now(), local)));
                }
                for (request, image) in batch {
                    if image.alive() {
                        let sources = request.sources(
                            local,
                            art.matches
                                .borrow()
                                .get(&request.yt)
                                .and_then(Option::as_ref),
                        );
                        let kind = if request.artist {
                            "Artistas"
                        } else {
                            "Portadas"
                        };
                        art.enqueue(
                            Load::Web {
                                client: session.api.http.clone(),
                                urls: sources,
                                kind,
                                pin: request.pinned,
                            },
                            request.key(),
                            image,
                            None,
                        );
                    }
                }
            }
        });
    }
    pub fn bind_storage(self: &Rc<Self>, http: &Client, raw: &str, image: &gtk::Image) {
        self.enqueue(
            Load::Web {
                client: http.clone(),
                urls: vec![raw.to_owned()],
                kind: if raw.contains("/public/avatars/") {
                    "Avatares"
                } else if super::music::valid_art(raw) {
                    "Portadas"
                } else {
                    "Playlists"
                },
                pin: false,
            },
            cache::digest(format!("url:{raw}").as_bytes()),
            ImageRef::Icon(image.downgrade()),
            None,
        );
    }
    fn enqueue(
        self: &Rc<Self>,
        origin: Load,
        key: String,
        image: ImageRef,
        recover: Option<(Session, Request)>,
    ) {
        let url = Sources {
            key,
            side: image.size(),
        };
        if self
            .missing
            .borrow()
            .get(&url)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        if let Some(texture) = self.ready.borrow().get(&url) {
            image.show(texture);
            return;
        }
        let mut waiting = self.waiting.borrow_mut();
        let list = waiting.entry(url.to_owned()).or_default();
        list.push(image);
        if list.len() > 1 {
            return;
        }
        if matches!(
            &origin,
            Load::Web {
                kind: "Avatares",
                ..
            }
        ) || recover.is_some()
        {
            self.tasks.borrow_mut().push_front((url, origin, recover));
        } else {
            self.tasks.borrow_mut().push_back((url, origin, recover));
        }
        if self.workers.get() >= 3 {
            return;
        }
        self.workers.set(self.workers.get() + 1);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Some(art) = weak.upgrade() {
                let Some((key, origin, recover)) = art.tasks.borrow_mut().pop_front() else {
                    art.workers.set(art.workers.get() - 1);
                    break;
                };
                if !art.waiting.borrow()[&key].iter().any(ImageRef::alive) {
                    art.waiting.borrow_mut().remove(&key);
                    continue;
                }
                let disk = art.disk.clone();
                let generation = disk.generation();
                let revision = art.revision.get();
                drop(art);
                let url = key.clone();
                let bytes = gio::spawn_blocking(move || origin.read(&url, &disk, generation))
                    .await
                    .ok()
                    .flatten();
                let Some(art) = weak.upgrade() else { return };
                if art.revision.get() != revision {
                    continue;
                }
                let images = art.waiting.borrow_mut().remove(&key).unwrap_or_default();
                if images.iter().all(|i| matches!(i, ImageRef::Offline)) {
                    continue;
                }
                if let Some((w, h, stride, bytes)) = bytes {
                    let texture =
                        gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &bytes, stride)
                            .upcast::<gdk::Texture>();
                    for image in images {
                        image.show(&texture);
                    }
                    let mut cache = art.ready.borrow_mut();
                    if cache.len() >= 80
                        && let Some(old) = cache.keys().next().cloned()
                    {
                        cache.remove(&old);
                    }
                    cache.insert(key, texture);
                } else if let Some((api, req)) = recover {
                    for image in images {
                        art.resolve(&api, req.clone(), image);
                    }
                } else {
                    let mut missing = art.missing.borrow_mut();
                    if missing.len() >= 256 {
                        missing.clear();
                    }
                    missing.insert(key, Instant::now());
                }
            }
        });
    }
}

// Sample saturated midtones of the decoded cover; each palette also has
// a light variant to preserve contrast with the playlist title.
pub(super) fn tint(texture: &gdk::Texture) -> &'static str {
    let (w, h) = (texture.width() as usize, texture.height() as usize);
    if w > 512 || h > 512 {
        return "shade-purple";
    }
    let mut bytes = vec![0; 4 * w * h];
    texture.download(&mut bytes, 4 * w);
    let mut sums = [0u64; 3];
    for &pixel in bytes.as_chunks::<4>().0.iter().step_by(53) {
        let [b, g, r, a] = u32::from_ne_bytes(pixel).to_le_bytes();
        if a < 128 {
            continue;
        }
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        if !(40..245).contains(&hi) {
            continue;
        }
        let weight = u64::from(hi - lo) + 1;
        for (sum, c) in sums.iter_mut().zip([r, g, b]) {
            *sum += u64::from(c) * weight;
        }
    }
    let [r, g, b] = sums;
    if r.max(g).max(b) * 9 <= r.min(g).min(b) * 10 {
        "shade-slate"
    } else if g >= r && g >= b {
        "shade-teal"
    } else if r >= b && r >= g {
        if b > g { "shade-rose" } else { "shade-amber" }
    } else if g > r {
        "shade-blue"
    } else {
        "shade-purple"
    }
}

impl super::Shell {
    pub(super) fn pin_art(&self) {
        let c = self.catalog.borrow();
        let keys = c
            .downloaded
            .iter()
            .filter_map(|&id| Request::track(&c, id).map(|r| r.key()))
            .collect::<Vec<_>>();
        let disk = self.cloud.art.borrow().disk.clone();
        gio::spawn_blocking(move || disk.pin_downloads(&keys));
    }
    pub(super) fn warm_art(self: &Rc<Self>) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let art = self.cloud.art.borrow().clone();
        if art.warming.replace(true) {
            self.notify("Ya se están preparando las carátulas.");
            return;
        }
        let c = self.catalog.borrow();
        let mut requests = c
            .downloaded
            .iter()
            .filter_map(|&id| Request::track(&c, id))
            .collect::<VecDeque<_>>();
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        self.notify("Preparando portadas para escuchar sin conexión…");
        glib::timeout_add_local(Duration::from_millis(350), move || {
            let Some(s) = weak
                .upgrade()
                .filter(|s| s.cloud.epoch.get() == epoch && art.warming.get())
            else {
                return glib::ControlFlow::Break;
            };
            if art.resolving.get() || !art.tasks.borrow().is_empty() || art.workers.get() != 0 {
                return glib::ControlFlow::Continue;
            }
            if requests.is_empty() {
                s.pin_art();
                art.warming.set(false);
                s.notify("Se prepararon las portadas disponibles.");
                if *s.view.borrow() == super::View::Settings {
                    s.page(false);
                }
                return glib::ControlFlow::Break;
            }
            for req in requests.drain(..requests.len().min(20)) {
                art.resolve(&api, req, ImageRef::Offline);
            }
            glib::ControlFlow::Continue
        });
    }
    pub(super) fn embedded_cover(&self, id: usize, size: i32) -> gtk::Image {
        let image = super::Icon::Music.image(size / 2);
        image.set_size_request(size, size);
        image.set_valign(gtk::Align::Center);
        image.set_halign(gtk::Align::Center);
        image.set_overflow(gtk::Overflow::Hidden);
        image.add_css_class("blank");
        if let Some(path) = self.catalog.borrow().media[id].path.clone()
            && let Ok(uri) = glib::filename_to_uri(&path, None)
        {
            let cache = Rc::downgrade(&self.cloud.art.borrow());
            image.connect_map(move |img| {
                if let Some(cache) = cache.upgrade() {
                    cache.enqueue(
                        Load::Embedded(path.clone()),
                        cache::digest(uri.as_bytes()),
                        ImageRef::Icon(img.downgrade()),
                        None,
                    );
                }
            });
            image.connect_paintable_notify(move |img| {
                img.set_pixel_size(size);
                img.remove_css_class("blank");
                img.add_css_class("cover");
            });
        }
        image
    }
    pub(super) fn artist_picture(&self, id: usize) -> gtk::Picture {
        let photo = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Cover)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        if self.demo {
            photo.set_paintable(Some(self.artwork(23 + id)));
        } else if let Some(api) = self.cloud.session.borrow().as_ref()
            && (!cfg!(test) || api.realtime_url().is_ok())
            && let Some(mut request) = Request::track(&self.catalog.borrow(), id)
        {
            let cache = Rc::downgrade(&self.cloud.art.borrow());
            let session = api.clone();
            request.artist = true;
            photo.connect_map(move |p| {
                if let Some(a) = cache.upgrade() {
                    a.resolve(&session, request.clone(), ImageRef::Hero(p.downgrade()))
                }
            });
        }
        photo
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "YouTube Music metadata and public artwork, no audio or account"]
    fn live_album_cache() {
        use super::super::music;
        let client = super::super::remote::client().unwrap();
        let query = "Cigarettes After Sex";
        let page = music::search(&client, query, None).unwrap();
        let (id, name) = music::exact_artist(query, &page.items).unwrap();
        let (artist, _) = music::discography(
            &client,
            music::Artist {
                id,
                name,
                ..Default::default()
            },
        )
        .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let disk = cache::Disk::new(tmp.path().into());
        let mut keys = vec![];
        for album in artist.albums.iter().filter(|a| !a.single).take(3) {
            let url = album
                .cover
                .as_deref()
                .filter(|url| music::valid_art(url))
                .expect("portada oficial");
            let key = Sources {
                key: cache::digest(format!("url:{url}").as_bytes()),
                side: 320,
            };
            let load = Load::Web {
                client: client.clone(),
                urls: vec![url.to_owned()],
                kind: "Portadas",
                pin: false,
            };
            assert!(load.read(&key, &disk, 0).is_some(), "{}", album.title);
            keys.push(key);
        }
        assert_eq!(keys.len(), 3);
        println!("{}", disk.manage(false, false).unwrap());
        drop(disk);
        let reopened = cache::Disk::new(tmp.path().into());
        let start = Instant::now();
        for key in &keys {
            let load = Load::Web {
                client: client.clone(),
                urls: vec![],
                kind: "Portadas",
                pin: false,
            };
            assert!(load.read(key, &reopened, 0).is_some());
        }
        println!("3 portadas desde SQLite sin red: {:?}", start.elapsed());
    }
    #[test]
    #[ignore = "Requires private GTK and an isolated XDG profile"]
    fn offline_restart() {
        use std::{io::Write, net::TcpListener};
        assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
        gtk::init().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/cover", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let mut input = [0; 4096];
            let _ = client.read(&mut input).unwrap();
            let bytes = include_bytes!("../../../../packages/ui/src/assets/icon-mark.png");
            write!(client,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
            client.write_all(bytes).unwrap();
        });
        let api = Session::fixture(uuid::Uuid::new_v4());
        let owner = api.owner.to_string();
        let first = Artwork::profile(&owner);
        let req = Request::thumbnail("demo0000000".into());
        let load = Load::Web {
            client: api.api.http.clone(),
            urls: vec![url],
            kind: "Portadas",
            pin: true,
        };
        let pixels = load
            .read(
                &Sources {
                    key: req.key(),
                    side: 96,
                },
                &first.disk,
                0,
            )
            .unwrap();
        assert_eq!(pixels.0, 96);
        drop(first);
        server.join().unwrap();
        let next = Rc::new(Artwork::profile(&owner));
        let img = gtk::Image::new();
        img.set_width_request(150);
        next.bind(&api, &req, &img);
        let start = Instant::now();
        glib::MainContext::default().block_on(async {
            while next.workers.get() > 0 || next.resolving.get() {
                assert!(start.elapsed() < Duration::from_secs(3));
                glib::timeout_future(Duration::from_millis(2)).await;
            }
        });
        assert!(img.has_css_class("loaded"));
        assert_eq!(img.paintable().unwrap().intrinsic_width(), 320);
        assert!(next.lan.get().is_none() && next.matches.borrow().is_empty());
        assert!(
            Artwork::profile("other")
                .disk
                .load(&req.key(), 96)
                .is_none()
        );
        println!(
            "Carátula restaurada sin consultas de red en {:?}",
            start.elapsed()
        );
    }
    #[test]
    fn whitelist_and_corrected_tracks() {
        for raw in [
            "https://i.scdn.co/image/abc",
            "https://lastfm.freetls.fastly.net/i/u/x.jpg",
            "https://is1-ssl.mzstatic.com/image.jpg",
            "https://e-cdns-images.dzcdn.net/images/cover/test",
        ] {
            assert!(cdn(raw).is_some());
            assert!(public_picture("https://test.supabase.co", raw, "avatars").is_none());
        }
        for raw in [
            "http://i.scdn.co/",
            "https://i.scdn.co.evil.example/",
            "https://evil.example/?i.scdn.co",
            "https://a@i.scdn.co/",
            "https://i.scdn.co:3000/",
            "https://localhost/",
        ] {
            assert!(cdn(raw).is_none());
        }
        let mut r = Request {
            yt: "demo0000000".into(),
            custom: None,
            edited: None,
            artist: false,
            pinned: false,
        };
        let m: Match = serde_json::from_value(serde_json::json!({
            "yt_id":r.yt, "status":"found", "matched_title":"Título",
            "matched_artist":"Artista",
            "cover_small_url":"https://is1-ssl.mzstatic.com/small.jpg",
            "cover_url":"https://is1-ssl.mzstatic.com/big.jpg"
        }))
        .unwrap();
        assert!(r.sources(true, Some(&m))[0].starts_with(cortex::HOME));
        assert!(r.sources(false, Some(&m))[0].ends_with("small.jpg"));
        r.edited = Some(("título".into(), "otro".into()));
        assert_eq!(
            r.sources(true, Some(&m)),
            ["https://i.ytimg.com/vi/demo0000000/hqdefault.jpg"]
        );
        r.edited = Some(("título".into(), "artista".into()));
        assert!(r.sources(true, Some(&m))[0].ends_with("small.jpg"));
        r.custom = Some("https://i.scdn.co/image/custom".into());
        assert!(r.sources(true, Some(&m))[0].ends_with("custom"));
    }

    #[test]
    fn crop_to_square() {
        let data = include_bytes!("../../../../packages/ui/src/assets/logotipo.png");
        let (w, h, stride, bytes) = decode(data.to_vec()).unwrap();
        assert!(w == h && w > 0 && w <= 300);
        assert_eq!(bytes.len(), stride * h as usize);
    }

    #[test]
    fn avatar_obeys_exif_without_rotating_upright_photos() {
        use gtk::gdk_pixbuf::{Colorspace, Pixbuf};
        for (orientation, expected) in [
            (None, [1, 2, 3, 4]),
            (Some("1"), [1, 2, 3, 4]),
            (Some("2"), [2, 1, 4, 3]),
            (Some("3"), [4, 3, 2, 1]),
            (Some("4"), [3, 4, 1, 2]),
            (Some("5"), [1, 3, 2, 4]),
            (Some("6"), [3, 1, 4, 2]),
            (Some("7"), [4, 2, 3, 1]),
            (Some("8"), [2, 4, 1, 3]),
        ] {
            let bytes =
                glib::Bytes::from_owned([1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255]);
            let pix = Pixbuf::from_bytes(&bytes, Colorspace::Rgb, true, 8, 2, 2, 8);
            if let Some(tag) = orientation {
                assert!(pix.set_option("orientation", tag));
            }
            let (_, _, _, out) = square_pixels(&pix).unwrap();
            assert_eq!([out[0], out[4], out[8], out[12]], expected);
        }
    }

    #[test]
    #[ignore = "Requires public image URLs and isolated GTK"]
    fn isolated_images() {
        gtk::init().unwrap();
        let http = super::super::remote::client().unwrap();
        let art = Rc::new(Artwork::default());
        let urls: Vec<String> =
            serde_json::from_str(&std::env::var("RITMIQ_CHECK_COVERS").unwrap()).unwrap();
        let images = urls
            .iter()
            .map(|url| {
                assert!(
                    public_picture(env!("VITE_SUPABASE_URL"), url, "playlist-covers").is_some()
                        || url.starts_with(&format!("{}/art/track/", cortex::HOME))
                        || url.starts_with("https://i.ytimg.com/vi/")
                );
                let image = gtk::Image::new();
                art.bind_storage(&http, url, &image);
                image
            })
            .collect::<Vec<_>>();
        glib::MainContext::default().block_on(async {
            while art.workers.get() > 0 {
                glib::timeout_future(Duration::from_millis(30)).await;
            }
        });
        let loaded = images
            .iter()
            .filter(|i| {
                i.has_css_class("loaded") && i.paintable().is_some_and(|p| p.is::<gdk::Texture>())
            })
            .count();
        println!("Imágenes cargadas: {loaded}/{}", images.len());
        assert!(!images.is_empty() && loaded == images.len());
    }
    #[test]
    fn only_own_public_images() {
        let base = "https://test.supabase.co";
        let url = format!("{base}/storage/v1/object/public/avatars/u/photo.jpg?t=1");
        assert!(storage(base, &url, "avatars").is_some());
        for bad in [
            url.replace("test.", "external."),
            url.replace("https:", "http:"),
            url.replace("avatars/", "avatars/../other/"),
            url.replace("public", "private"),
        ] {
            assert!(storage(base, &bad, "avatars").is_none());
        }
    }
}
