//! GTK shell. A window owns its controller and all callbacks hold weak references.
mod access;
mod account;
mod art;
mod audio_cache;
mod audio_check;
mod catalog;
mod collection;
mod community;
mod connection;
mod cortex;
mod discovery;
mod highlights;
mod history;
mod jam;
mod library;
mod listening;
mod live;
mod local;
mod lyrics;
mod metadata;
pub mod model;
mod mpris;
mod music;
mod music_account;
mod panels;
mod pictures;
mod player;
mod preview;
mod quality;
mod quick_search;
mod ranking;
mod recommendations;
mod remote;
mod reporting;
mod search;
mod search_index;
mod social;
mod stats;
mod store;
mod sync;
mod transfers;
mod views;

use super::{
    activity::{self, Metric},
    assets::{self, Icon},
    components::{self as ui, column, heading, label, row},
    layout::*,
    theme::{self, Theme},
};
use catalog::{Browser, Catalog, FAVORITES, Sort, Tab};
use gtk::{Align, PolicyType, accessible::Property, gdk, glib, prelude::*};
use model::{Layout, Panel, Panels, Player, TRACKS, View};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub struct Shell {
    demo: bool,
    cloud: account::Cloud,
    social: social::Social,
    jam: jam::Jam,
    stats: stats::Stats,
    daily: glib::WeakRef<gtk::Button>,
    sound: local::Sound,
    listening: listening::Listening,
    mpris: RefCell<Option<mpris::Server>>,
    pub root: gtk::Overlay,
    frame: gtk::Box,
    modal: gtk::Overlay,
    modal_body: gtk::ScrolledWindow,
    account_slot: gtk::Box,
    pub search: gtk::Entry,
    pub sidebar: gtk::ScrolledWindow,
    pub bar: gtk::Box,
    pub main: gtk::ScrolledWindow,
    page_stage: gtk::Overlay,
    pub footer: gtk::Box,
    pub queue: gtk::Box,
    pub detail: gtk::Box,
    pub keys: gtk::EventControllerKey,
    layout: Cell<Layout>,
    dimensions: Cell<(i32, i32)>,
    panels: RefCell<Panels>,
    view: RefCell<View>,
    history: RefCell<Vec<(View, Browser)>>,
    catalog: RefCell<Catalog>,
    browser: RefCell<Browser>,
    selection_bar: RefCell<Option<gtk::Box>>,
    theme: Cell<Theme>,
    reduced: Cell<bool>,
    updating: Cell<bool>,
    player: RefCell<Player>,
    reporting: reporting::Reporting,
    online: search::Online,
    quick: quick_search::Quick,
    tunnel: RefCell<Option<connection::Tunnel>>,
    suggestions: recommendations::Suggestions,
    transport: RefCell<Option<player::Transport>>,
    clock: RefCell<Option<glib::SourceId>>,
    volume: Cell<i32>,
    unmuted: Cell<i32>,
    covers: [std::cell::OnceCell<gtk::Svg>; 32],
    song_rows: RefCell<Vec<(usize, gtk::Box)>>,
    playlist_play: glib::WeakRef<gtk::Button>,
    song_ids: RefCell<Vec<usize>>,
    lyrics: RefCell<Vec<gtk::Button>>,
    lyric_times: RefCell<Vec<u64>>,
    lyric_active: Cell<Option<usize>>,
}

fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn scroll(class: &str) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .css_classes([class])
        .hscrollbar_policy(PolicyType::External)
        .vscrollbar_policy(PolicyType::Automatic)
        .vexpand(true)
        .build()
}

// Mount only the rows GTK needs to display and prefetch. The factory owns
// the stable sequence for this render; the window is held weakly.
fn virtual_rows<T: 'static>(
    shell: &Rc<Shell>,
    rows: Vec<T>,
    render: impl Fn(&Rc<Shell>, &T) -> gtk::Widget + 'static,
) -> gtk::ListView {
    let model = gtk::StringList::new(&vec![""; rows.len()]);
    let factory = gtk::SignalListItemFactory::new();
    let weak = Rc::downgrade(shell);
    let epoch = shell.cloud.epoch.get();
    factory.connect_bind(move |_, obj| {
        let item = obj.downcast_ref::<gtk::ListItem>().unwrap();
        if let Some(s) = weak.upgrade()
            && s.cloud.epoch.get() == epoch
            && let Some(data) = rows.get(item.position() as usize)
        {
            item.set_selectable(false);
            item.set_activatable(false);
            item.set_child(Some(&render(&s, data)));
        }
    });
    factory.connect_unbind(|_, obj| {
        obj.downcast_ref::<gtk::ListItem>()
            .unwrap()
            .set_child(gtk::Widget::NONE);
    });
    let list = gtk::ListView::new(Some(gtk::NoSelection::new(Some(model))), Some(factory));
    list.add_css_class("virtual");
    list
}

fn text(value: &str, class: &str) -> gtk::Label {
    let line = label(value, class);
    line.set_ellipsize(pango::EllipsizeMode::End);
    line.set_max_width_chars(1);
    line.set_hexpand(true);
    line
}

fn name(button: &gtk::Button, value: &str) {
    button.update_property(&[Property::Label(value)]);
    button.set_tooltip_text(Some(value));
}

impl Shell {
    /// Fixture-only controller kept for the visual regression suite.
    pub fn build() -> Rc<Self> {
        Self::create(true)
    }

    pub fn local() -> Rc<Self> {
        Self::create(false)
    }

    fn create(demo: bool) -> Rc<Self> {
        let root = gtk::Overlay::new();
        root.set_size_request(934, 560);
        root.add_css_class("shell");
        theme::attach(&root, Theme::Dark);
        let sizing = gtk::DrawingArea::new();
        sizing.set_can_target(false);
        root.set_child(Some(&sizing));
        let frame = column(GAP);
        frame.set_margin_top(GAP);
        frame.set_margin_start(GAP);
        frame.set_margin_end(GAP);
        root.add_overlay(&frame);
        let body = row(GAP);
        body.set_vexpand(true);
        frame.append(&body);
        let sidebar = scroll("sidebar");
        sidebar.set_hexpand(false);
        body.append(&sidebar);
        let middle = column(GAP);
        middle.set_hexpand(true);
        body.append(&middle);
        let bar = row(12);
        bar.add_css_class("topbar");
        let search = gtk::Entry::builder()
            .placeholder_text("Busca canciones, artistas o álbumes…")
            .max_length(1024)
            .css_classes(["search"])
            .width_chars(1)
            .build();
        search.update_property(&[Property::Label("Buscar en la biblioteca")]);
        let input = gtk::Overlay::new();
        input.set_child(Some(&search));
        let hint = label(" Ctrl   K ", "shortcut");
        hint.set_halign(Align::End);
        hint.set_valign(Align::Center);
        hint.set_can_target(false);
        input.add_overlay(&hint);
        bar.append(&input);
        let spacer = row(0);
        spacer.set_hexpand(true);
        bar.append(&spacer);
        let account_slot = row(12);
        account_slot.set_halign(Align::End);
        account_slot.set_valign(Align::Center);
        bar.append(&account_slot);
        middle.append(&bar);
        let main = scroll("main");
        let page_stage = gtk::Overlay::new();
        page_stage.set_vexpand(true);
        page_stage.set_child(Some(&main));
        middle.append(&page_stage);
        // Empty slots retain their 8px grid gaps, as in Electron.
        let queue = column(0);
        let detail = column(0);
        for panel in [&queue, &detail] {
            panel.add_css_class("side-panel");
            panel.set_hexpand(false);
            panel.set_overflow(gtk::Overflow::Hidden);
            body.append(panel);
        }
        let footer = row(0);
        footer.add_css_class("player");
        frame.append(&footer);
        let quick = quick_search::Quick::new(&root);
        let modal = gtk::Overlay::builder()
            .visible(false)
            .css_classes(["veil"])
            .build();
        let backdrop = gtk::Box::new(gtk::Orientation::Vertical, 0);
        modal.set_child(Some(&backdrop));
        let modal_body = gtk::ScrolledWindow::builder()
            .halign(Align::Center)
            .valign(Align::Center)
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(610)
            .css_classes(["modal-body"])
            .accessible_role(gtk::AccessibleRole::Dialog)
            .build();
        modal.add_overlay(&modal_body);
        root.add_overlay(&modal);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        root.add_controller(keys.clone());
        let panels = Panels::default();
        let sound = local::Sound::new(&root);
        let shell = Rc::new(Self {
            demo,
            social: Default::default(),
            jam: Default::default(),
            stats: Default::default(),
            daily: Default::default(),
            cloud: account::Cloud::default(),
            sound,
            listening: Default::default(),
            mpris: RefCell::default(),
            root,
            frame,
            modal,
            modal_body,
            account_slot,
            search,
            sidebar,
            bar,
            main,
            page_stage,
            footer,
            queue,
            detail,
            keys,
            dimensions: Cell::new((1280, 840)),
            layout: Cell::new(panels.layout(1280, 840)),
            panels: RefCell::new(panels),
            view: RefCell::new(View::Home),
            history: RefCell::default(),
            catalog: RefCell::new(if demo {
                Catalog::default()
            } else {
                Catalog::local()
            }),
            browser: RefCell::default(),
            selection_bar: RefCell::default(),
            theme: Cell::default(),
            reduced: Cell::default(),
            updating: Cell::default(),
            player: RefCell::default(),
            reporting: Default::default(),
            online: Default::default(),
            quick,
            tunnel: Default::default(),
            suggestions: Default::default(),
            clock: RefCell::default(),
            transport: RefCell::default(),
            volume: Cell::new(75),
            unmuted: Cell::new(75),
            song_rows: RefCell::default(),
            playlist_play: Default::default(),
            song_ids: RefCell::default(),
            lyrics: RefCell::default(),
            lyric_times: Default::default(),
            lyric_active: Default::default(),
            covers: Default::default(),
        });
        if !demo {
            shell.file_controls();
        }
        shell.account();
        let outside = gtk::GestureClick::new();
        let weak = Rc::downgrade(&shell);
        outside.connect_released(move |_, _, _, _| {
            if let Some(s) = weak.upgrade() {
                s.back();
            }
        });
        backdrop.add_controller(outside);
        shell.events(&sizing, &hint);
        shell.quick_events();
        let weak = Rc::downgrade(&shell);
        let motion = Cell::new(shell.root.has_css_class("motion"));
        shell.root.connect_css_classes_notify(move |root| {
            let active = root.has_css_class("motion");
            if motion.replace(active) != active
                && let Some(s) = weak.upgrade()
            {
                if !active {
                    s.finish_transition();
                }
                s.listening.stop();
                s.sync_visualizer();
            }
        });
        shell.reflow(1280, 840, true);
        shell
    }

    fn click(self: &Rc<Self>, button: &gtk::Button, action: impl Fn(&Rc<Self>) + 'static) {
        let weak = Rc::downgrade(self);
        button.set_cursor_from_name(Some("pointer"));
        button.connect_clicked(move |_| {
            if let Some(shell) = weak.upgrade() {
                action(&shell)
            }
        });
    }

    fn link(self: &Rc<Self>, button: &gtk::Button, view: View) {
        self.click(button, move |s| s.navigate(view.clone()));
    }

    fn artwork(&self, id: usize) -> &gtk::Svg {
        let index = id % self.covers.len();
        self.covers[index].get_or_init(|| {
            gtk::Svg::from_bytes(&glib::Bytes::from_static(model::artwork(index).as_bytes()))
        })
    }

    fn software_renderer(&self) -> bool {
        self.root
            .native()
            .and_then(|n| n.renderer())
            .is_some_and(|r| r.is::<gtk::gsk::CairoRenderer>())
    }

    fn cover(&self, id: usize, size: i32) -> gtk::Image {
        gtk::Image::builder()
            .paintable(self.artwork(id))
            .css_classes(["cover"])
            .pixel_size(size)
            .valign(Align::Center)
            .halign(Align::Center)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .overflow(gtk::Overflow::Hidden)
            .build()
    }

    fn list_art(&self, index: usize, size: i32) -> gtk::Widget {
        if let Some(art) = self
            .catalog
            .borrow()
            .lists
            .get(&index)
            .and_then(|list| list.art)
        {
            return self.cover(art, size).upcast();
        }
        if index != FAVORITES
            && let Some(url) = self.catalog.borrow().playlist_cover(index)
            && let Some(image) = self.stored_picture(url, "playlist-covers", size)
        {
            return image.upcast();
        }
        if index != FAVORITES
            && self.connected()
            && let Some(&id) = self.catalog.borrow().tracks(index).first()
        {
            return self.cloud_cover(id, size).upcast();
        }
        let icon = if index == 0 {
            Icon::Heart.filled(size / 2)
        } else {
            Icon::Music.image(size / 2)
        };
        icon.add_css_class(if index == 0 {
            "heart-art"
        } else {
            "library-art"
        });
        icon.set_size_request(size, size);
        icon.set_valign(Align::Center);
        icon.upcast()
    }

    fn account(self: &Rc<Self>) {
        clear(&self.account_slot);
        if !self.demo && !self.connected() {
            let open = ui::icon_button(Icon::FolderPlus, "Abrir archivos de audio · Ctrl+O");
            self.click(&open, |s| s.choose_files());
            self.account_slot.append(&open);
            let account = ui::icon_button(Icon::User, "Cuenta y sincronización");
            self.link(&account, View::Account);
            self.account_slot.append(&account);
            return;
        }
        if self.connected() && !self.demo {
            self.route_indicator();
        }
        let avatar = self.avatar(36);
        let profile = gtk::Overlay::new();
        profile.set_size_request(36, 36);
        profile.set_halign(Align::Center);
        profile.set_valign(Align::Center);
        profile.set_child(Some(&avatar));
        let dot = row(0);
        dot.add_css_class("online");
        dot.set_halign(Align::End);
        dot.set_valign(Align::End);
        dot.set_can_target(false);
        profile.add_overlay(&dot);
        let menu = gtk::MenuButton::builder()
            .halign(Align::End)
            .valign(Align::Center)
            .always_show_arrow(false)
            .child(&profile)
            .css_classes(["account-menu"])
            .tooltip_text("Cuenta")
            .build();
        menu.update_property(&[Property::Label("Cuenta")]);
        let popup = gtk::Popover::new();
        let choices = column(4);
        choices.set_width_request(232);
        let display = self.display_name();
        let handle = self
            .social
            .profile
            .borrow()
            .as_ref()
            .map(|p| p.handle())
            .unwrap_or_default();
        choices.append(&text(&display, "track-title"));
        choices.append(&text(
            if self.demo {
                "Perfil de muestra · sin audio"
            } else {
                &handle
            },
            "secondary",
        ));
        choices.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        if !self.demo {
            let open = ui::button(
                "Abrir archivos · Ctrl+O",
                Some(Icon::FolderPlus),
                ui::Variant::Ghost,
                ui::Size::Small,
            );
            self.click(
                &open,
                glib::clone!(
                    #[weak]
                    popup,
                    move |s| {
                        popup.popdown();
                        s.choose_files();
                    }
                ),
            );
            choices.append(&open);
        }
        for (caption, view, icon) in [
            ("Mi perfil", View::Profile, Icon::User),
            ("Tu actividad", View::Stats, Icon::TrendingUp),
            ("Historial", View::History, Icon::Clock),
            ("Cuenta y sincronización", View::Account, Icon::Cloud),
            ("Ajustes", View::Settings, Icon::Settings),
            ("Atajos de teclado", View::Help, Icon::Info),
        ] {
            if self.demo && matches!(view, View::Account | View::History) {
                continue;
            }
            let line = row(10);
            line.append(&icon.image(16));
            line.append(&text(caption, "nav-label"));
            let button = gtk::Button::builder()
                .child(&line)
                .css_classes(["option"])
                .build();
            name(&button, caption);
            button.connect_clicked(glib::clone!(
                #[weak]
                popup,
                move |_| popup.popdown()
            ));
            self.link(&button, view);
            choices.append(&button);
        }
        popup.set_child(Some(&choices));
        menu.set_popover(Some(&popup));
        self.account_slot.append(&menu);
    }

    fn events(self: &Rc<Self>, sizing: &gtk::DrawingArea, hint: &gtk::Label) {
        self.root.connect_map(|root| {
            if root
                .native()
                .and_then(|n| n.renderer())
                .is_some_and(|r| r.is::<gtk::gsk::CairoRenderer>())
            {
                root.add_css_class("software");
            } else {
                root.remove_css_class("software");
            }
        });
        let weak = Rc::downgrade(self);
        sizing.connect_resize(move |_, w, h| {
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(s) = weak.upgrade()
                    && (w, h) != s.dimensions.get()
                {
                    s.reflow(w, h, false);
                }
            });
        });
        let weak = Rc::downgrade(self);
        let hint = hint.clone();
        self.search.connect_changed(move |entry| {
            let Some(s) = weak.upgrade() else { return };
            let query = entry.text().trim().to_owned();
            hint.set_visible(query.is_empty());
            entry.set_icon_from_paintable(
                gtk::EntryIconPosition::Secondary,
                if query.is_empty() {
                    None
                } else {
                    Icon::X.image(16).paintable()
                }
                .as_ref(),
            );
            if s.updating.get() {
                return;
            }
            if !s.demo && s.edit_search(&query) {
                return;
            }
            let searching = matches!(*s.view.borrow(), View::Search(_));
            if query.is_empty() {
                if searching {
                    s.back();
                }
            } else if searching {
                s.browser.borrow_mut().page = 0;
                s.view.replace(View::Search(query));
                s.page(true);
            } else {
                s.navigate(View::Search(query));
            }
        });
        self.search.connect_icon_release(|entry, position| {
            if position == gtk::EntryIconPosition::Secondary {
                entry.set_text("");
                entry.grab_focus();
            }
        });
        self.search
            .set_icon_tooltip_text(gtk::EntryIconPosition::Secondary, Some("Limpiar búsqueda"));
        let weak = Rc::downgrade(self);
        self.search.connect_activate(move |entry| {
            if let Some(s) = weak.upgrade()
                && !entry.text().trim().is_empty()
            {
                s.submit_search(entry.text().trim().to_owned());
                if let Some(root) = entry.root() {
                    root.set_focus(gtk::Widget::NONE);
                }
            }
        });
        let weak = Rc::downgrade(self);
        self.keys.connect_key_pressed(move |_, key, _, state| {
            let Some(s) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            s.shortcut(key, state).into()
        });
        let mouse = gtk::GestureClick::new();
        mouse.set_button(8);
        let weak = Rc::downgrade(self);
        mouse.connect_pressed(move |_, _, _, _| {
            if let Some(s) = weak.upgrade() {
                s.back()
            }
        });
        self.root.add_controller(mouse);
    }

    fn shortcut(self: &Rc<Self>, key: gdk::Key, state: gdk::ModifierType) -> bool {
        use gdk::Key;
        let focus = self.root.root().and_then(|r| r.focus());
        if self.quick_key(key) {
            return true;
        }
        if self.modal.is_visible() {
            if key == Key::Escape
                || (key == Key::Left && state.contains(gdk::ModifierType::ALT_MASK))
            {
                self.back();
                return true;
            }
            return false;
        }
        if focus
            .as_ref()
            .is_some_and(|f| f.ancestor(gtk::Popover::static_type()).is_some())
        {
            return false;
        }
        if state.contains(gdk::ModifierType::CONTROL_MASK) {
            if key == Key::o && !self.demo {
                self.choose_files();
                return true;
            }
            if key == Key::a
                && self.browser.borrow().selected.is_some()
                && !focus.as_ref().is_some_and(|f| f.is::<gtk::Text>())
            {
                self.select_all();
                return true;
            }
            if key != Key::k || self.root.has_css_class("access") {
                return false;
            }
            self.search.grab_focus();
            self.search.select_region(0, -1);
            return true;
        }
        if state.contains(gdk::ModifierType::ALT_MASK) {
            if key != Key::Left {
                return false;
            }
            self.back();
            return true;
        }
        if key == Key::Escape {
            if self.browser.borrow().selected.is_some() {
                self.selection_mode(false);
            } else if !self.search.text().is_empty() {
                self.search.set_text("");
            } else if focus.as_ref().is_some_and(|f| f.is::<gtk::Text>()) {
                if let Some(root) = self.root.root() {
                    root.set_focus(gtk::Widget::NONE);
                }
            } else if let Some(panel) = self.top_panel() {
                self.toggle_panel(panel);
            } else {
                self.back();
            }
            return true;
        }
        if self.root.has_css_class("access")
            || focus.as_ref().is_some_and(|f| {
                f.is::<gtk::Text>()
                    || f.is::<gtk::Scale>()
                    || f.is::<gtk::CheckButton>()
                    || f.is::<gtk::DropDown>()
                    || f.ancestor(gtk::DropDown::static_type()).is_some()
            })
        {
            return false;
        }
        match key {
            Key::slash => {
                self.search.grab_focus();
            }
            Key::question => self.navigate(View::Help),
            Key::space => self.toggle_play(),
            Key::Left => self.change_player(|p| p.previous()),
            Key::Right => self.change_player(|p| p.next(glib::random_int(), false)),
            Key::Up => self.set_volume(self.volume.get() + 5),
            Key::Down => self.set_volume(self.volume.get() - 5),
            Key::m | Key::M => self.mute(),
            _ => return false,
        }
        true
    }

    pub fn navigate(self: &Rc<Self>, view: View) {
        if *self.view.borrow() == view {
            self.main.vadjustment().set_value(0.0);
            return;
        }
        let old = self.view.replace(view);
        let mut history = self.history.borrow_mut();
        let mut previous = self.browser.take();
        if matches!(old, View::Search(_)) {
            previous.search_scroll = self.main.vadjustment().value();
            previous.search_tab = self.online.tab.get();
        }
        history.push((old, previous));
        if history.len() > 64 {
            history.remove(0);
        }
        drop(history);
        self.transition_page();
    }

    pub fn back(self: &Rc<Self>) {
        if matches!(*self.view.borrow(), View::Welcome(_)) {
            self.save_option("welcome-v1", "done");
        }
        let (view, browse) = self.history.borrow_mut().pop().unwrap_or_default();
        if let View::Search(q) = &view {
            self.restore_search(q);
            self.online.tab.set(browse.search_tab);
            let top = browse.search_scroll;
            let weak = Rc::downgrade(self);
            let query = q.clone();
            self.main.add_tick_callback(move |_, _| {
                if let Some(s) = weak.upgrade()
                    && matches!(&*s.view.borrow(),View::Search(text) if text==&query)
                {
                    s.main.vadjustment().set_value(top);
                }
                glib::ControlFlow::Break
            });
        }
        self.browser.replace(browse);
        self.view.replace(view);
        self.transition_page();
    }

    fn finish_transition(&self) {
        if let Some(previous) = self.main.next_sibling() {
            self.page_stage.remove_overlay(&previous);
        }
    }

    fn transition_page(self: &Rc<Self>) {
        // Retain only the last painted viewport. The new page owns input from
        // the first frame; neither the old list nor its callbacks stay mounted.
        let animate = self.root.has_css_class("motion")
            && self.main.is_mapped()
            && !self.root.has_css_class("access")
            && !self.modal.is_visible()
            && !self.dialog_view()
            && !matches!(*self.view.borrow(), View::Search(_) | View::Account);
        let frame = animate.then(|| gtk::WidgetPaintable::new(Some(&self.main)).current_image());
        self.show_page();
        let Some(frame) = frame.filter(|p| p.intrinsic_width() > 0 && p.intrinsic_height() > 0)
        else {
            return;
        };
        let previous = gtk::Picture::builder()
            .paintable(&frame)
            .can_shrink(true)
            .content_fit(gtk::ContentFit::Fill)
            .can_target(false)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .css_classes(["previous-page"])
            .build();
        self.page_stage.add_overlay(&previous);
        let start = Cell::new(None);
        previous.add_tick_callback(move |picture, clock| {
            let now = clock.frame_time();
            let first = start.get().unwrap_or(now);
            start.set(Some(first));
            let t = (now - first) as f64 / 160_000.;
            if t >= 1. {
                if let Some(stage) = picture.parent().and_downcast::<gtk::Overlay>() {
                    stage.remove_overlay(picture);
                }
                return glib::ControlFlow::Break;
            }
            picture.set_opacity(0.9 * (1. - t).powi(2));
            glib::ControlFlow::Continue
        });
    }

    fn show_page(self: &Rc<Self>) {
        self.dismiss_search();
        self.finish_transition();
        self.access_layout();
        let stale = matches!(*self.view.borrow(),View::Playlist(id)|View::EditList(Some(id),_)|View::AddSongs(id) if !self.catalog.borrow().lists.contains_key(&id));
        if stale {
            self.view.replace(View::Library);
            self.browser.take();
        }
        self.updating.set(true);
        let view = self.view.borrow();
        let query = if let View::Search(q) = &*view {
            self.restore_search(q);
            q.as_str()
        } else {
            ""
        };
        if self.search.text() != query {
            self.search.set_text(query);
        }
        self.updating.set(false);
        if !self.dialog_view() {
            self.navigation();
        }
        self.page(true);
    }

    pub fn toggle_panel(self: &Rc<Self>, panel: Panel) {
        self.panels.borrow_mut().toggle(panel, self.layout.get());
        let (w, h) = self.dimensions.get();
        self.reflow(w, h, false);
    }

    fn top_panel(&self) -> Option<Panel> {
        self.panels.borrow().top()
    }

    fn reflow(self: &Rc<Self>, width: i32, height: i32, first: bool) {
        self.finish_transition();
        let (old_w, _) = self.dimensions.replace((width, height));
        self.resize_access(width);
        self.modal_body
            .set_max_content_height((height - 64).clamp(340, 720));
        let next = self.panels.borrow().layout(width, height);
        let prev = self.layout.replace(next);
        self.sidebar.set_width_request(next.sidebar);
        self.search.set_width_request(
            (next.center
                - if self.demo || self.connected() {
                    84
                } else {
                    144
                })
            .min(560),
        );
        if first || prev.sidebar != next.sidebar {
            self.navigation();
        }
        // Keep the search, scroll position and controls alive during live resize.
        // Only rebuild the content when its grid or hero changes shape.
        let breaks = |l: Layout, w: i32| {
            (
                (l.center - 2 * INSET + 8) / 188,
                l.center < 600,
                l.center < 540,
                l.center < 648,
                w < 1100,
                w < 1150,
                l.center >= 1380,
            )
        };
        let editing = matches!(
            *self.view.borrow(),
            View::EditList(..)
                | View::AddSongs(_)
                | View::Account
                | View::Profile
                | View::Friends
                | View::Jam
                | View::Welcome(_)
                | View::History
                | View::Award { .. }
                | View::ShareTrack(_)
                | View::ShareList(_)
        );
        if first || (!editing && breaks(prev, old_w) != breaks(next, width)) {
            self.page(false);
        }
        let rebuild = first || prev.compact != next.compact || (old_w < 1080) != (width < 1080);
        if rebuild {
            self.build_transport();
        }
        self.size_transport(width);
        let panels = first || prev.queue != next.queue || prev.detail != next.detail;
        if panels {
            self.draw_panels();
        }
        if rebuild || panels {
            self.update_transport();
        }
    }

    fn navigation(self: &Rc<Self>) {
        let rail = self.layout.get().sidebar == RAIL;
        let content = column(4);
        content.add_css_class(if rail { "rail" } else { "nav" });
        let brand = gtk::Button::new();
        brand.add_css_class("brand");
        if rail {
            brand.set_child(Some(&Icon::Disc3.image(24)));
        } else {
            brand.set_child(Some(&assets::logo(86)));
        }
        name(&brand, "Ritmiq — Inicio");
        self.link(&brand, View::Home);
        content.append(&brand);
        let add = |title: &str, view: View, graphic: gtk::Widget, list: bool| {
            let line = row(12);
            line.append(&graphic);
            if !rail {
                line.append(&text(title, "nav-label"));
            }
            let button = gtk::Button::builder()
                .child(&line)
                .css_classes(["nav-link"])
                .build();
            if list {
                button.add_css_class("list-link");
            }
            if *self.view.borrow() == view
                || view == View::Friends
                    && matches!(
                        *self.view.borrow(),
                        View::Jam | View::ShareList(_) | View::ShareTrack(_)
                    )
            {
                button.add_css_class("selected");
            }
            name(&button, title);
            if let View::Playlist(id) = view {
                self.attach_list_drag(&button, id);
                if !rail && !self.catalog.borrow().tracks(id).is_empty() {
                    self.quick_play(&line, id, "side-play");
                }
            }
            self.link(&button, view);
            content.append(&button);
        };
        for (title, view, icon) in [
            ("Inicio", View::Home, Icon::Home),
            ("Biblioteca", View::Library, Icon::Library),
            ("Descargas", View::Downloads, Icon::ArrowDownToLine),
            ("Amigos", View::Friends, Icon::Users),
            ("Ajustes", View::Settings, Icon::Settings),
        ] {
            if !self.demo && !self.connected() && matches!(view, View::Friends | View::Downloads) {
                continue;
            }
            add(title, view, icon.image(20).upcast(), false);
        }
        if !rail {
            content.append(&label("PLAYLISTS", "nav-heading"));
        }
        let catalog = self.catalog.borrow();
        for &index in catalog.list_ids() {
            add(
                &catalog.lists[&index].title,
                View::Playlist(index),
                self.list_art(index, 28),
                true,
            );
        }
        self.sidebar.set_child(Some(&content));
    }
}
