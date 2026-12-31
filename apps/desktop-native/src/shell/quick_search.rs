use super::{social::Shared, *};
use std::time::Duration;

pub(super) fn duration(sec: Option<u64>) -> String {
    sec.filter(|v| *v > 0)
        .map(model::time)
        .unwrap_or_else(|| "—".into())
}

pub(super) struct Quick {
    panel: gtk::ScrolledWindow,
    body: gtk::Box,
    buttons: RefCell<Vec<gtk::Button>>,
    selected: Cell<Option<usize>>,
    timeout: RefCell<Option<glib::SourceId>>,
}
impl Quick {
    pub fn new(root: &gtk::Overlay) -> Self {
        let body = column(2);
        let panel = gtk::ScrolledWindow::builder()
            .child(&body)
            .visible(false)
            .halign(Align::Start)
            .valign(Align::Start)
            .css_classes(["suggestions"])
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(420)
            .build();
        root.add_overlay(&panel);
        Self {
            body,
            panel,
            buttons: Default::default(),
            selected: Default::default(),
            timeout: Default::default(),
        }
    }
    pub fn visible(&self) -> bool {
        self.panel.is_visible()
    }
    fn cancel(&self) {
        if let Some(source) = self.timeout.take() {
            source.remove();
        }
    }
    pub fn clear(&self) {
        self.cancel();
        self.panel.set_visible(false);
        self.selected.set(None);
        self.buttons.borrow_mut().clear();
        clear(&self.body);
    }
    fn add(&self, b: &gtk::Button) {
        b.set_focus_on_click(false);
        self.body.append(b);
        self.buttons.borrow_mut().push(b.clone());
    }
}

fn can_suggest(query: &str) -> bool {
    (3..=128).contains(&query.chars().count())
        && !private_input(query)
        && !query.contains('/')
        && !query.contains('\\')
}
pub(super) fn private_input(query: &str) -> bool {
    query.contains("://")
        || query.contains('@')
        || query.contains('?')
        || query.starts_with('/')
        || query.contains('\\')
}

impl Shell {
    pub(super) fn search_settings(self: &Rc<Self>, body: &gtk::Box) {
        if !self.connected() {
            return;
        }
        let line = row(10);
        line.append(&text("Sugerencias en línea al escribir", "track-title"));
        let toggle = ui::switch("Sugerencias en línea al escribir");
        let key = format!("search-auto:{}", self.owner());
        toggle.set_active(self.option_value(&key).as_deref() != Some("off"));
        let weak = Rc::downgrade(self);
        toggle.connect_active_notify(move |b| {
            if let Some(s) = weak.upgrade() {
                s.save_option(&key, if b.is_active() { "on" } else { "off" });
                if !b.is_active() {
                    s.quick.cancel();
                    s.online.reset();
                }
            }
        });
        line.append(&toggle);
        body.append(&line);
    }
    fn recent_queries(&self) -> Vec<String> {
        self.option_value(&format!("search-recent:{}", self.owner()))
            .and_then(|data| serde_json::from_str(&data).ok())
            .unwrap_or_default()
    }
    pub(super) fn remember_query(&self, query: &str) {
        if self.demo || private_input(query) || query.is_empty() || query.len() > 256 {
            return;
        }
        let mut recent = self.recent_queries();
        recent.retain(|q| model::fold(q) != model::fold(query));
        recent.insert(0, query.into());
        recent.truncate(12);
        self.save_option(
            &format!("search-recent:{}", self.owner()),
            &serde_json::to_string(&recent).unwrap(),
        );
    }
    pub(super) fn dismiss_search(&self) {
        self.quick.clear();
    }
    pub(super) fn quick_events(self: &Rc<Self>) {
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        focus.connect_enter(move |_| {
            if let Some(s) = weak.upgrade()
                && !s.demo
                && !s.updating.get()
            {
                s.show_quick();
            }
        });
        let weak = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            if let Some(s) = weak.upgrade() {
                s.dismiss_search();
            }
        });
        self.search.add_controller(focus);
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        click.connect_pressed(move |_, _, x, y| {
            let Some(s) = weak.upgrade() else { return };
            let point = gtk::graphene::Point::new(x as f32, y as f32);
            if s.search
                .compute_bounds(&s.root)
                .is_some_and(|b| b.contains_point(&point))
            {
                if !s.demo && !s.quick.visible() {
                    s.show_quick();
                }
            } else if s.quick.visible()
                && !s
                    .quick
                    .panel
                    .compute_bounds(&s.root)
                    .is_some_and(|b| b.contains_point(&point))
            {
                s.dismiss_search();
            }
        });
        self.root.add_controller(click);
    }
    pub(super) fn edit_search(self: &Rc<Self>, query: &str) -> bool {
        self.quick.cancel();
        if !self.has_search(query) {
            self.online.reset();
        }
        self.quick.selected.set(None);
        if query.is_empty() {
            self.dismiss_search();
            return false;
        }
        if !self
            .root
            .root()
            .and_then(|r| r.focus())
            .is_some_and(|w| w.is_ancestor(&self.search))
        {
            return false;
        }
        self.show_quick();
        if self.connected()
            && can_suggest(query)
            && self
                .option_value(&format!("search-auto:{}", self.owner()))
                .as_deref()
                != Some("off")
        {
            let weak = Rc::downgrade(self);
            let q = query.to_owned();
            let id = glib::timeout_add_local_once(Duration::from_millis(300), move || {
                if let Some(s) = weak.upgrade() {
                    s.quick.timeout.take();
                    if s.quick.visible() && s.search.text().trim() == q {
                        s.quick_lookup(q);
                    }
                }
            });
            self.quick.timeout.replace(Some(id));
        }
        true
    }
    pub(super) fn submit_search(self: &Rc<Self>, query: String) {
        self.dismiss_search();
        self.remember_query(&query);
        self.restore_search(&query);
        self.navigate(View::Search(query.clone()));
        if self.connected() && !self.has_search(&query) {
            self.search_online(query);
        }
    }
    pub(super) fn quick_key(&self, key: gdk::Key) -> bool {
        if !self.quick.visible() {
            return false;
        }
        use gdk::Key;
        if key == Key::Escape {
            self.dismiss_search();
            return true;
        }
        let buttons = self.quick.buttons.borrow();
        if buttons.is_empty() {
            return false;
        }
        let current = self.quick.selected.get();
        let n = buttons.len();
        let i = match key {
            Key::Down => current.map_or(0, |i| (i + 1) % n),
            Key::Up => current.map_or(n - 1, |i| (i + n - 1) % n),
            Key::Return | Key::KP_Enter if current.is_some() => {
                let button = buttons[current.unwrap()].clone();
                drop(buttons);
                button.emit_clicked();
                return true;
            }
            _ => return false,
        };
        if let Some(old) = current {
            buttons[old].remove_css_class("cursor");
        }
        buttons[i].add_css_class("cursor");
        self.quick.selected.set(Some(i));
        if let Some(b) = buttons[i].compute_bounds(&self.quick.body) {
            self.quick
                .panel
                .vadjustment()
                .clamp_page(b.y() as f64, (b.y() + b.height()) as f64);
        }
        true
    }
    pub(super) fn search_picture(self: &Rc<Self>, track: &Shared, size: i32) -> gtk::Image {
        if let Some(id) = self.catalog.borrow().by_video(&track.yt_id) {
            return self.cloud_cover(id, size);
        }
        let img = Icon::Music.image(size / 2);
        img.set_size_request(size, size);
        img.set_halign(Align::Center);
        img.set_valign(Align::Center);
        img.set_overflow(gtk::Overflow::Hidden);
        img.add_css_class("cover");
        img.add_css_class("tint-0");
        let weak = Rc::downgrade(self);
        let req = art::Request::thumbnail(track.yt_id.clone());
        img.connect_map(move |img| {
            if let Some(s) = weak.upgrade()
                && let Some(api) = s.cloud.session.borrow().as_ref()
                && (!cfg!(test) || api.realtime_url().is_ok())
            {
                s.cloud.art.borrow().bind(api, &req, img);
            }
        });
        img.connect_paintable_notify(move |img| img.set_pixel_size(size));
        img
    }
    pub(super) fn show_quick(self: &Rc<Self>) {
        if self.modal.is_visible() || self.root.has_css_class("access") {
            return;
        }
        let Some(rect) = self.search.compute_bounds(&self.root) else {
            return;
        };
        let quick = &self.quick;
        let q = self.search.text().trim().to_owned();
        let selection = quick.selected.take();
        quick.buttons.borrow_mut().clear();
        clear(&quick.body);
        quick.panel.set_margin_start(rect.x() as i32);
        quick
            .panel
            .set_margin_top((rect.y() + rect.height()) as i32 + 6);
        quick
            .panel
            .set_width_request((rect.width() as i32).max(280));
        quick
            .panel
            .set_max_content_height((self.root.height() - 180).clamp(210, 440));
        if q.is_empty() {
            let recent = self.recent_queries();
            if recent.is_empty() {
                quick.panel.set_visible(false);
                return;
            }
            let header = row(8);
            header.append(&text("RECIENTES", "quick-heading"));
            let forget = community::button("Borrar historial", Icon::Trash2);
            forget.set_focus_on_click(false);
            self.click(&forget, |s| {
                s.save_option(&format!("search-recent:{}", s.owner()), "[]");
                s.clear_search_cache();
                s.dismiss_search();
            });
            header.append(&forget);
            quick.body.append(&header);
            for query in recent.into_iter().take(6) {
                let b = gtk::Button::builder()
                    .child(&text(&query, "track-title"))
                    .build();
                self.click(&b, move |s| {
                    s.search.set_text(&query);
                    s.submit_search(query.clone());
                });
                quick.add(&b);
            }
        } else {
            let c = self.catalog.borrow();
            let local: Vec<_> = c
                .matches(&q)
                .into_iter()
                .filter(|id| super::ranking::local_song(&c.media[*id]))
                .collect();
            if !local.is_empty() {
                quick
                    .body
                    .append(&label("EN TU BIBLIOTECA", "quick-heading"));
                for id in local.into_iter().take(3) {
                    let line = self.track(id, 36);
                    line.append(&label(&duration(Some(c.media[id].seconds)), "time"));
                    line.append(&Icon::Play.filled(14));
                    let b = gtk::Button::builder().child(&line).build();
                    let query = q.clone();
                    self.click(&b, move |s| {
                        s.remember_query(&query);
                        s.dismiss_search();
                        s.play(vec![id], 0);
                    });
                    quick.add(&b);
                }
            }
            drop(c);
            let hits = self.quick_hits(&q);
            if !hits.is_empty() {
                quick.body.append(&label("CANCIONES", "quick-heading"));
                for t in hits {
                    let line = row(10);
                    line.append(&self.search_picture(&t, 36));
                    let info = column(1);
                    info.append(&text(&t.title, "track-title"));
                    info.append(&text(&self.quick_caption(&t), "secondary"));
                    line.append(&info);
                    line.append(&label(&duration(t.duration_seconds), "time"));
                    line.append(&Icon::Play.filled(14));
                    let b = gtk::Button::builder().child(&line).build();
                    let query = q.clone();
                    self.click(&b, move |s| {
                        s.remember_query(&query);
                        s.dismiss_search();
                        s.listen_result(&t);
                    });
                    quick.add(&b);
                }
            }
            let all = ui::button(
                "Ver todos los resultados",
                Some(Icon::Search),
                ui::Variant::Ghost,
                ui::Size::Small,
            );
            all.add_css_class("go-search");
            self.click(&all, move |s| s.submit_search(q.clone()));
            quick.add(&all);
        }
        if let Some(i) = selection.filter(|i| *i < quick.buttons.borrow().len()) {
            quick.buttons.borrow()[i].add_css_class("cursor");
            quick.selected.set(Some(i));
        }
        quick.panel.set_visible(true);
    }
}

#[test]
fn private_queries_are_not_suggested() {
    for q in [
        "ab",
        "https://youtu.be/demo0000000",
        "/home/music",
        "user@example.org",
        "foo?key=x",
    ] {
        assert!(!can_suggest(q));
    }
    assert!(can_suggest("artista título"));
}
