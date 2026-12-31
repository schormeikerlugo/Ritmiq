use super::*;
use crate::spectrum::BARS;
use gtk::gio;
use std::{collections::HashMap, time::Duration};

pub(super) struct Listening {
    enabled: Cell<bool>,
    notifications: Cell<bool>,
    notification_id: Rc<Cell<u32>>,
    notification_epoch: Rc<Cell<u64>>,
    last_track: Cell<Option<usize>>,
    area: glib::WeakRef<gtk::DrawingArea>,
    timer: RefCell<Option<glib::SourceId>>,
    levels: Rc<Cell<[f32; BARS]>>,
}
impl Default for Listening {
    fn default() -> Self {
        Self {
            enabled: Cell::default(),
            notifications: Cell::default(),
            notification_id: Default::default(),
            notification_epoch: Default::default(),
            last_track: Cell::default(),
            area: Default::default(),
            timer: RefCell::default(),
            levels: Rc::new(Cell::new([0.; BARS])),
        }
    }
}
impl Listening {
    pub fn invalidate_notice(&self) {
        self.notification_epoch
            .set(self.notification_epoch.get().wrapping_add(1));
    }
    pub fn stop(&self) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
        self.levels.set([0.; BARS]);
        if let Some(area) = self.area.upgrade() {
            area.remove_css_class("receiving");
            area.queue_draw();
        }
    }
    pub fn detach(&self) {
        self.stop();
        self.area.set(None);
    }
}
impl Drop for Listening {
    fn drop(&mut self) {
        self.detach();
    }
}

#[cfg(test)]
#[test]
#[ignore = "Necesita Broadway y dbus-run-session privados"]
fn isolated_notices() {
    assert_eq!(
        std::env::var("RITMIQ_TEST_NOTICES").as_deref(),
        Ok("isolated")
    );
    assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
    gtk::init().unwrap();
    let context = glib::MainContext::default();
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
    const NAME: &str = "org.freedesktop.Notifications";
    let xml=gio::DBusNodeInfo::for_xml(r#"<node><interface name="org.freedesktop.Notifications">
            <method name="Notify">
            <arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/>
            <arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/>
            <arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/>
            </method></interface></node>"#).unwrap();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let capture = seen.clone();
    let object = bus
        .register_object(
            "/org/freedesktop/Notifications",
            &xml.lookup_interface(NAME).unwrap(),
        )
        .method_call(move |_, _, _, _, _, args, reply| {
            capture.borrow_mut().push(args);
            let id = capture.borrow().len() as u32;
            reply.return_value(Some(&(id,).to_variant()));
        })
        .build()
        .unwrap();
    let acquired = Rc::new(Cell::new(false));
    let flag = acquired.clone();
    let owner = gio::bus_own_name_on_connection(
        &bus,
        NAME,
        gio::BusNameOwnerFlags::DO_NOT_QUEUE,
        move |_, _| flag.set(true),
        |_, _| {},
    );
    let wait = |ready: &dyn Fn() -> bool| {
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        while !ready() {
            assert!(
                std::time::Instant::now() < deadline,
                "Tiempo de espera del bus agotado"
            );
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    wait(&|| acquired.get());
    let s = Shell::local();
    s.catalog.replace(Catalog::default());
    let window = gtk::Window::builder().child(&s.root).build();
    assert!(!window.is_active());
    s.track_notification(0);
    assert!(seen.borrow().is_empty());
    s.listening.notifications.set(true);
    s.track_notification(1);
    wait(&|| s.listening.notification_id.get() == 1);
    s.track_notification(1);
    s.track_notification(2);
    wait(&|| s.listening.notification_id.get() == 2);
    let calls = seen.borrow();
    assert_eq!(calls.len(), 2);
    for (i, call) in calls.iter().enumerate() {
        assert_eq!(call.child_get::<u32>(1), i as u32);
        assert_eq!(call.child_get::<String>(3), TRACKS[i + 1].title);
        let hints = call.child_get::<HashMap<String, glib::Variant>>(6);
        assert_eq!(hints["suppress-sound"].get::<bool>(), Some(true));
    }
    gio::bus_unown_name(owner);
    bus.unregister_object(object).unwrap();
    window.destroy();
}
impl Shell {
    pub(super) fn load_listening_options(&self) {
        self.listening.invalidate_notice();
        self.listening.detach();
        self.listening
            .enabled
            .set(self.option_value("visualizer").as_deref() == Some("on"));
        self.listening.notifications.set(
            self.option_value(&format!("notify-track:{}", self.owner()))
                .as_deref()
                == Some("on"),
        );
        self.listening.last_track.take();
        self.listening.notification_id.set(0);
    }
    fn visual_switch(self: &Rc<Self>) -> gtk::Switch {
        let control = ui::switch("Visualizador de audio");
        control.add_css_class("spectrum-toggle");
        control.set_active(self.listening.enabled.get());
        let weak = Rc::downgrade(self);
        control.connect_active_notify(move |toggle| {
            let Some(s) = weak.upgrade() else { return };
            let on = toggle.is_active();
            if s.listening.enabled.replace(on) == on {
                return;
            }
            s.save_option("visualizer", if on { "on" } else { "off" });
            if let Some(area) = s.listening.area.upgrade() {
                area.set_visible(on);
            }
            s.sync_visualizer();
            // The same switch may be visible in Settings and the side panel.
            if *s.view.borrow() == View::Settings {
                if toggle.is_ancestor(&s.detail) {
                    s.page(false);
                } else if s.layout.get().detail == Some(Panel::Artist) {
                    s.draw_panels();
                }
            }
        });
        control
    }
    pub(super) fn listening_preferences(self: &Rc<Self>, page: &gtk::Box) {
        let line = views::setting_row(
            "Visualizador",
            "Muestra el espectro en el panel de la canción",
        );
        line.append(&self.visual_switch());
        page.append(&line);
        let line = views::setting_row(
            "Avisos de canción",
            "Muestra título y artista en Linux cuando Ritmiq no tiene el foco",
        );
        let toggle = ui::switch("Avisos de canción en segundo plano");
        toggle.add_css_class("notify-toggle");
        toggle.set_active(self.listening.notifications.get());
        let weak = Rc::downgrade(self);
        toggle.connect_active_notify(move |toggle| {
            if let Some(s) = weak.upgrade() {
                s.listening.notifications.set(toggle.is_active());
                s.listening.invalidate_notice();
                s.save_option(
                    &format!("notify-track:{}", s.owner()),
                    if toggle.is_active() { "on" } else { "off" },
                );
            }
        });
        line.append(&toggle);
        page.append(&line);
    }
    pub(super) fn now_playing(self: &Rc<Self>, list: &gtk::Box, id: usize) {
        let head = row(8);
        head.append(&text("AHORA SUENA", "eyebrow"));
        let toggle = self.visual_switch();
        toggle.set_tooltip_text(Some("Visualizador de audio"));
        head.append(&toggle);
        list.append(&head);
        let current = self.track(id, 60);
        current.add_css_class("now-track");
        list.append(&current);
        let area = gtk::DrawingArea::builder()
            .content_height(90)
            .hexpand(true)
            .css_classes(["spectrum"])
            .visible(self.listening.enabled.get())
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        self.listening.area.set(Some(&area));
        let levels = self.listening.levels.clone();
        area.set_draw_func(move |w, cr, width, height| {
            let (width, height) = (width as f64, height as f64);
            let color = w.color();
            let gradient = gtk::cairo::LinearGradient::new(0., 0., 0., height);
            for (p, opacity) in [(0., 1.), (1., 0.35)] {
                gradient.add_color_stop_rgba(
                    p,
                    color.red().into(),
                    color.green().into(),
                    color.blue().into(),
                    opacity,
                );
            }
            let _ = cr.set_source(&gradient);
            let step = width / BARS as f64;
            let stroke = (step * 0.62).max(1.);
            cr.set_line_width(stroke);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            for (i, power) in levels.get().iter().enumerate() {
                let x = (i as f64 + 0.5) * step;
                let y = height - stroke / 2.;
                cr.move_to(x, y);
                cr.line_to(x, y - (f64::from(*power) * (height - stroke)).max(0.1));
            }
            let _ = cr.stroke();
        });
        let weak = Rc::downgrade(self);
        area.connect_map(move |_| {
            if let Some(s) = weak.upgrade() {
                s.sync_visualizer();
            }
        });
        let weak = Rc::downgrade(self);
        area.connect_unmap(move |area| {
            if let Some(s) = weak.upgrade()
                && s.listening.area.upgrade().as_ref() == Some(area)
            {
                s.listening.stop();
            }
        });
        list.append(&area);
    }
    pub(super) fn sync_visualizer(&self) {
        let live = &self.listening;
        if !live.enabled.get() || !self.player.borrow().playing || self.preparing() {
            live.stop();
            return;
        }
        if live.timer.borrow().is_some() {
            return;
        }
        let Some(area) = live.area.upgrade().filter(|w| w.is_mapped()) else {
            return;
        };
        let Some(mut fft) = self
            .sound
            .engine
            .borrow()
            .as_ref()
            .and_then(|e| e.analyzer())
        else {
            return;
        };
        let levels = live.levels.clone();
        let weak = area.downgrade();
        let period = if !self.root.has_css_class("motion") {
            250
        } else if self.software_renderer() {
            83
        } else {
            40
        };
        let timer = glib::timeout_add_local(Duration::from_millis(period), move || {
            let Some(area) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let Some(bins) = fft.levels() else {
                return glib::ControlFlow::Continue;
            };
            if bins.iter().any(|v| *v > 0.02) {
                area.add_css_class("receiving");
            }
            let old = levels.get();
            levels.set(std::array::from_fn(|i| old[i] * 0.5 + bins[i] * 0.5));
            area.queue_draw();
            glib::ControlFlow::Continue
        });
        live.timer.replace(Some(timer));
    }
    pub(super) fn track_notification(&self, id: usize) {
        let state = &self.listening;
        if state.last_track.replace(Some(id)) == Some(id) || !state.notifications.get() {
            return;
        }
        let Some(window) = self.root.root().and_downcast::<gtk::Window>() else {
            return;
        };
        if window.is_active() {
            return;
        }
        let item = &self.catalog.borrow().media[id];
        let title = item.title.clone();
        let artist = glib::markup_escape_text(&item.artist).to_string();
        let key = state.notification_id.clone();
        let epoch = state.notification_epoch.clone();
        let ticket = epoch.get();
        let weak = window.downgrade();
        let previous = key.get();
        glib::spawn_future_local(async move {
            let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else {
                return;
            };
            if epoch.get() != ticket || weak.upgrade().is_none_or(|w| w.is_active()) {
                return;
            }
            let hints = HashMap::from([
                ("suppress-sound", true.to_variant()),
                ("transient", true.to_variant()),
            ]);
            let args = (
                "Ritmiq",
                previous,
                "audio-x-generic",
                title,
                artist,
                Vec::<String>::new(),
                hints,
                5000i32,
            )
                .to_variant();
            if let Ok(reply) = bus
                .call_future(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    "org.freedesktop.Notifications",
                    "Notify",
                    Some(&args),
                    Some(glib::VariantTy::new("(u)").unwrap()),
                    gio::DBusCallFlags::NONE,
                    3000,
                )
                .await
                && epoch.get() == ticket
            {
                key.set(reply.child_get::<u32>(0));
            }
        });
    }
}
