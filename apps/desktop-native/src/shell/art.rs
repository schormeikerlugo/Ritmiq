//! Cortex's public, cached 300px JPEGs. No bearer token, third-party URLs or redirects.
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

type ImageRef = glib::WeakRef<gtk::Image>;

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
        if !valid_video(yt) || self.missing.borrow().contains(yt) {
            return;
        }
        if let Some(texture) = self.ready.borrow().get(yt) {
            image.set_paintable(Some(texture));
            return;
        }
        let mut waiting = self.waiting.borrow_mut();
        let list = waiting.entry(yt.to_owned()).or_default();
        list.push(image.downgrade());
        if list.len() > 1 {
            return;
        }
        self.tasks.borrow_mut().push_back(yt.to_owned());
        if self.workers.get() >= 3 {
            return;
        }
        self.workers.set(self.workers.get() + 1);
        let weak = Rc::downgrade(self);
        let http = http.clone();
        glib::spawn_future_local(async move {
            while let Some(art) = weak.upgrade() {
                let Some(yt) = art.tasks.borrow_mut().pop_front() else {
                    art.workers.set(art.workers.get() - 1);
                    break;
                };
                if !art.waiting.borrow()[&yt]
                    .iter()
                    .any(|w| w.upgrade().is_some())
                {
                    art.waiting.borrow_mut().remove(&yt);
                    continue;
                }
                drop(art);
                let client = http.clone();
                let url = format!("{CORTEX}/art/track/{yt}?s=300");
                let bytes = gio::spawn_blocking(move || {
                    let r = client
                        .get(url)
                        .timeout(Duration::from_secs(5))
                        .send()
                        .ok()?;
                    if r.status() != 200 || r.headers().get("content-type")? != "image/jpeg" {
                        return None;
                    }
                    let mut data = Vec::new();
                    r.take(1_048_577).read_to_end(&mut data).ok()?;
                    (data.len() <= 1_048_576 && data.starts_with(&[0xff, 0xd8])).then_some(data)
                })
                .await
                .ok()
                .flatten();
                let Some(art) = weak.upgrade() else { return };
                let images = art.waiting.borrow_mut().remove(&yt).unwrap_or_default();
                if let Some(texture) =
                    bytes.and_then(|b| gdk::Texture::from_bytes(&glib::Bytes::from_owned(b)).ok())
                {
                    for image in images.into_iter().filter_map(|w| w.upgrade()) {
                        image.set_paintable(Some(&texture));
                    }
                    let mut cache = art.ready.borrow_mut();
                    if cache.len() >= 48 {
                        cache.clear();
                    }
                    cache.insert(yt, texture);
                } else {
                    art.missing.borrow_mut().insert(yt);
                }
            }
        });
    }
}
