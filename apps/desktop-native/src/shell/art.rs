//! Public thumbnails from Cortex and our own Supabase storage. No bearer or redirects.
use super::{remote::CORTEX, sync::valid_video};
use gtk::{gdk, gio, glib, prelude::*};
use reqwest::blocking::Client;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    io::Read,
    rc::Rc,
    time::Duration,
};

enum ImageRef {
    Icon(glib::WeakRef<gtk::Image>),
    Hero(glib::WeakRef<gtk::Picture>),
}
impl ImageRef {
    fn alive(&self) -> bool {
        match self {
            Self::Icon(i) => i.upgrade().is_some(),
            Self::Hero(p) => p.upgrade().is_some(),
        }
    }
    fn show(&self, texture: &gdk::Texture) {
        match self {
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

pub(super) fn storage(base: &str, raw: &str, bucket: &str) -> Option<String> {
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

#[derive(Default)]
pub(super) struct Artwork {
    waiting: RefCell<HashMap<String, Vec<ImageRef>>>,
    tasks: RefCell<VecDeque<String>>,
    missing: RefCell<HashSet<String>>,
    ready: RefCell<HashMap<String, gdk::Texture>>,
    workers: Cell<usize>,
}

impl Artwork {
    pub fn bind(self: &Rc<Self>, http: &Client, yt: &str, image: &gtk::Image) {
        if valid_video(yt) {
            self.enqueue(
                http,
                &format!("{CORTEX}/art/track/{yt}?s=300"),
                ImageRef::Icon(image.downgrade()),
            );
        }
    }
    pub fn artist(self: &Rc<Self>, http: &Client, yt: &str, picture: &gtk::Picture) {
        if valid_video(yt) {
            self.enqueue(
                http,
                &format!("{CORTEX}/art/artist/{yt}"),
                ImageRef::Hero(picture.downgrade()),
            );
        }
    }
    pub fn bind_storage(
        self: &Rc<Self>,
        http: &Client,
        raw: &str,
        bucket: &str,
        image: &gtk::Image,
    ) {
        if let Some(url) = storage(env!("VITE_SUPABASE_URL"), raw, bucket) {
            self.enqueue(http, &url, ImageRef::Icon(image.downgrade()));
        }
    }
    fn enqueue(self: &Rc<Self>, http: &Client, url: &str, image: ImageRef) {
        if self.missing.borrow().contains(url) {
            return;
        }
        if let Some(texture) = self.ready.borrow().get(url) {
            image.show(texture);
            return;
        }
        let mut waiting = self.waiting.borrow_mut();
        let list = waiting.entry(url.to_owned()).or_default();
        list.push(image);
        if list.len() > 1 {
            return;
        }
        self.tasks.borrow_mut().push_back(url.to_owned());
        if self.workers.get() >= 3 {
            return;
        }
        self.workers.set(self.workers.get() + 1);
        let weak = Rc::downgrade(self);
        let http = http.clone();
        glib::spawn_future_local(async move {
            while let Some(art) = weak.upgrade() {
                let Some(key) = art.tasks.borrow_mut().pop_front() else {
                    art.workers.set(art.workers.get() - 1);
                    break;
                };
                if !art.waiting.borrow()[&key].iter().any(ImageRef::alive) {
                    art.waiting.borrow_mut().remove(&key);
                    continue;
                }
                drop(art);
                let client = http.clone();
                let url = key.clone();
                let bytes = gio::spawn_blocking(move || {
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
                            || data.get(8..12) == Some(b"WEBP"))
                    {
                        return None;
                    }
                    // Bound decoded storage, including original playlist covers.
                    let input = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(data));
                    let pix = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
                        &input,
                        300,
                        300,
                        true,
                        gio::Cancellable::NONE,
                    )
                    .ok()?;
                    let pix = if pix.has_alpha() {
                        pix
                    } else {
                        pix.add_alpha(false, 0, 0, 0).ok()?
                    };
                    Some((
                        pix.width(),
                        pix.height(),
                        pix.rowstride() as usize,
                        pix.read_pixel_bytes(),
                    ))
                })
                .await
                .ok()
                .flatten();
                let Some(art) = weak.upgrade() else { return };
                let images = art.waiting.borrow_mut().remove(&key).unwrap_or_default();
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
                } else {
                    art.missing.borrow_mut().insert(key);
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
    pub(super) fn artist_picture(&self, id: usize) -> gtk::Picture {
        let photo = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Cover)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        if self.demo {
            photo.set_paintable(Some(self.artwork(23 + id)));
        } else if let Some(api) = self.cloud.session.borrow().as_ref()
            && (!cfg!(test) || api.realtime_url().is_ok())
            && let Some(yt) = self
                .catalog
                .borrow()
                .cloud
                .tracks
                .get(&id)
                .and_then(|i| i.yt.clone())
        {
            let cache = Rc::downgrade(&self.cloud.art.borrow());
            let http = api.api.http.clone();
            photo.connect_map(move |p| {
                if let Some(a) = cache.upgrade() {
                    a.artist(&http, &yt, p)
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
