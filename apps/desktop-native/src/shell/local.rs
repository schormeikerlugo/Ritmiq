use super::*;
use crate::audio::{self, Engine, Event, FileTrack, Settings};
use gtk::gio;
use std::{path::PathBuf, time::Duration};

pub(super) struct Sound {
    pub(super) route: Cell<Option<&'static str>>,
    started: Cell<std::time::Instant>,
    pub(super) latency: std::sync::Arc<std::sync::Mutex<Option<(&'static str, u128)>>>,
    pub(super) engine: RefCell<Option<Engine>>,
    epoch: Cell<u64>,
    request: Cell<u64>,
    settings: Cell<Settings>,
    dirty: Cell<bool>,
    counted: Cell<bool>,
    fade_ms: Cell<u64>,
    fade_timer: RefCell<Option<glib::SourceId>>,
    notice: gtk::Label,
    notice_id: Cell<u64>,
}

impl Sound {
    fn preferences() -> PathBuf {
        glib::user_config_dir().join("ritmiq-native/audio.ini")
    }
    pub(super) fn loaded(&self) -> bool {
        self.engine.borrow().is_some()
    }
    pub fn new(root: &gtk::Overlay) -> Self {
        let notice = gtk::Label::builder()
            .halign(Align::Center)
            .valign(Align::End)
            .margin_bottom(108)
            .max_width_chars(52)
            .wrap(true)
            .visible(false)
            .css_classes(["audio-notice"])
            .accessible_role(gtk::AccessibleRole::Status)
            .build();
        root.add_overlay(&notice);
        Self {
            route: Cell::default(),
            started: Cell::new(std::time::Instant::now()),
            latency: Default::default(),
            engine: RefCell::default(),
            epoch: Cell::default(),
            request: Cell::default(),
            settings: Cell::default(),
            dirty: Cell::default(),
            counted: Cell::default(),
            fade_ms: Cell::default(),
            fade_timer: RefCell::default(),
            notice,
            notice_id: Cell::default(),
        }
    }

    fn unload(&self) {
        self.route.set(None);
        self.stop_fade();
        self.epoch.set(self.epoch.get().wrapping_add(1));
        self.engine.take();
    }
    fn stop_fade(&self) {
        if let Some(id) = self.fade_timer.take() {
            id.remove();
        }
    }
}

impl Shell {
    pub(super) fn notify(self: &Rc<Self>, message: &str) {
        let id = self.sound.notice_id.get().wrapping_add(1);
        self.sound.notice_id.set(id);
        self.sound.notice.set_label(message);
        self.sound.notice.set_visible(true);
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_secs(6), move || {
            if let Some(s) = weak.upgrade()
                && s.sound.notice_id.get() == id
            {
                s.sound.notice.set_visible(false);
            }
        });
    }
    pub fn shutdown(&self) {
        self.finish_listen(true);
        self.listening.invalidate_notice();
        self.listening.stop();
        self.stop_clock();
        self.sound
            .request
            .set(self.sound.request.get().wrapping_add(1));
        self.sound.unload();
        if self.sound.dirty.replace(false)
            && let Err(e) = self.sound.settings.get().save(&Sound::preferences())
        {
            eprintln!("No se pudieron guardar los ajustes de audio: {e}");
        }
    }

    pub(super) fn file_controls(self: &Rc<Self>) {
        self.sound
            .settings
            .set(Settings::load(&Sound::preferences()));
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, v, _, _| {
            if let (Ok(files), Some(s)) = (v.get::<gdk::FileList>(), weak.upgrade()) {
                s.open_files(
                    files
                        .files()
                        .into_iter()
                        .filter_map(|file| file.path())
                        .collect(),
                );
                return true;
            }
            false
        });
        self.root.add_controller(drop);
    }

    pub(super) fn choose_files(self: &Rc<Self>) {
        let Some(window) = self.root.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Archivos de audio"));
        for extension in audio::EXTENSIONS {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let picker = gtk::FileDialog::builder()
            .title("Abrir audio local")
            .filters(&filters)
            .build();
        let weak = Rc::downgrade(self);
        picker.open_multiple(Some(&window), gio::Cancellable::NONE, move |result| {
            let Some(s) = weak.upgrade() else { return };
            match result {
                Ok(files) => s.open_files(
                    files
                        .iter::<gio::File>()
                        .filter_map(|file| file.ok()?.path())
                        .collect(),
                ),
                Err(e)
                    if e.matches(gtk::DialogError::Dismissed)
                        || e.matches(gtk::DialogError::Cancelled) => {}
                Err(_) => s.notify("No se pudo abrir el selector de archivos."),
            }
        });
    }

    /// Read metadata outside GTK. Never follow URLs or copy user media.
    pub fn open_files(self: &Rc<Self>, paths: Vec<PathBuf>) {
        if self.demo {
            return;
        }
        let request = self.sound.request.get().wrapping_add(1);
        self.sound.request.set(request);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let total = paths.len();
            let imported = gio::spawn_blocking(move || {
                // Scan plugins alongside local metadata, never on the login path.
                let _ = audio::init();
                paths
                    .iter()
                    .filter_map(|p| FileTrack::read(p).ok())
                    .collect::<Vec<_>>()
            })
            .await;
            let Some(s) = weak.upgrade() else { return };
            if request != s.sound.request.get() {
                return;
            }
            let Ok(imported) = imported else {
                s.notify("No se pudieron leer los archivos.");
                return;
            };
            if imported.is_empty() {
                s.notify("Selecciona archivos locales de audio compatibles.");
                return;
            }
            if imported.len() != total {
                s.notify("Algunos archivos no se pudieron abrir.");
            }
            let mut ids = Vec::new();
            {
                let mut catalog = s.catalog.borrow_mut();
                for track in imported {
                    let id = catalog.import(track);
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            s.persist();
            if *s.view.borrow() != View::Home {
                s.navigate(View::Home);
            } else {
                s.page(true);
            }
            s.play(ids, 0);
        });
    }

    pub(super) fn local_home(self: &Rc<Self>, content: &gtk::Box) {
        let tracks = self.catalog.borrow().songs(&Browser::default());
        if self.connected() {
            self.cloud_home(content, tracks);
            return;
        }
        if tracks.is_empty() {
            let empty = column(18);
            empty.add_css_class("local-welcome");
            empty.set_valign(Align::Center);
            empty.set_vexpand(true);
            let icon = Icon::Music2.image(42);
            icon.add_css_class("local-note");
            icon.set_halign(Align::Center);
            empty.append(&icon);
            let title = heading("Tu música", 1);
            title.set_halign(Align::Center);
            empty.append(&title);
            let subtitle = label(
                "Arrastra tus archivos de audio aquí o ábrelos desde el equipo.",
                "secondary",
            );
            subtitle.set_wrap(true);
            subtitle.set_justify(gtk::Justification::Center);
            subtitle.set_halign(Align::Center);
            empty.append(&subtitle);
            let open = ui::button(
                "Abrir archivos",
                Some(Icon::FolderPlus),
                ui::Variant::Primary,
                ui::Size::Large,
            );
            open.add_css_class("pill");
            open.set_halign(Align::Center);
            self.click(&open, |s| s.choose_files());
            empty.append(&open);
            let formats = label("Ctrl+O   ·   MP3, M4A, FLAC, WAV, Ogg y Opus", "mono");
            formats.set_halign(Align::Center);
            formats.set_wrap(true);
            empty.append(&formats);
            content.append(&empty);
        } else {
            content.append(&heading("Tu música", 1));
            let tools = row(12);
            let open = ui::button(
                "Abrir archivos",
                Some(Icon::FolderPlus),
                ui::Variant::Subtle,
                ui::Size::Medium,
            );
            self.click(&open, |s| s.choose_files());
            tools.append(&open);
            tools.append(&text(
                &format!("{} archivos locales", tracks.len()),
                "secondary",
            ));
            content.append(&tools);
            self.songs(content, tracks);
        }
    }

    pub(super) fn failed(self: &Rc<Self>, message: &str) {
        self.finish_listen(true);
        self.flush_plays();
        self.sound.unload();
        self.player.borrow_mut().playing = false;
        self.jam_failed();
        self.stop_clock();
        self.update_transport();
        self.notify(&format!("No se pudo reproducir el archivo. {message}"));
    }

    pub(super) fn load_audio(self: &Rc<Self>) {
        self.sound.started.set(std::time::Instant::now());
        self.finish_listen(true);
        self.flush_plays();
        self.listening.invalidate_notice();
        self.listening.stop();
        self.sound.unload();
        let (id, _, playing) = self.position();
        let Some(id) = id.filter(|_| playing) else {
            return;
        };
        let path = {
            let catalog = self.catalog.borrow();
            let t = &catalog.media[id];
            self.player.borrow_mut().duration_ms = Some(t.seconds * 1000);
            t.path.clone()
        };
        let path = path
            .filter(|p| p.is_file())
            .or_else(|| self.preview_path(id))
            .or_else(|| self.replay_key(id).filter(|path| audio_cache::hit(path)));
        let Some(path) = path else {
            if self.preview(id, true) {
                return;
            }
            self.failed("Falta la ruta local.");
            return;
        };
        self.open_source(id, transfers::Source::File(path));
    }

    fn replay_key(&self, id: usize) -> Option<PathBuf> {
        let catalog = self.catalog.borrow();
        if !catalog.library.contains(&id) {
            return None;
        }
        let track = catalog.cloud.tracks.get(&id)?;
        let owner = self.cloud.session.borrow().as_ref()?.owner;
        audio_cache::key(owner, track.id, track.yt.as_deref()?)
    }
    pub(super) fn open_source(self: &Rc<Self>, id: usize, source: transfers::Source) {
        let save = matches!(&source,transfers::Source::Stream(url) if url.query_pairs().any(|(key,_)|key=="sig"));
        let route = match &source {
            transfers::Source::Stream(url) => cortex::transport(url),
            transfers::Source::File(_) if self.catalog.borrow().media[id].path.is_none() => {
                "Copia temporal"
            }
            _ => "Archivo local",
        };
        let remote = matches!(source, transfers::Source::Stream(_));
        let epoch = self.sound.epoch.get();
        let weak = Rc::downgrade(self);
        let callback = move |event| {
            // Drop/swap the old pipeline only after its bus callback returns.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                let Some(s) = weak.upgrade() else { return };
                if epoch != s.sound.epoch.get() {
                    return;
                }
                match event {
                    Event::End => {
                        if s.following() {
                            s.player.borrow_mut().playing = false;
                            s.stop_clock();
                            s.update_transport();
                        } else if s.player.borrow().playing {
                            s.change_player(|p| p.next(glib::random_int(), true))
                        }
                    }
                    Event::Failed(_) if remote && s.position().2 => {
                        s.sound.unload();
                        s.hide_presence();
                        s.report_seek();
                        s.listening.stop();
                        if !s.preview(id, false) {
                            s.failed("Cortex no está disponible.");
                        }
                    }
                    Event::Failed(message) => s.failed(&message),
                    Event::Ready => {
                        s.poll_audio();
                        s.jam_ready();
                    }
                }
            });
        };
        let engine = match source {
            transfers::Source::File(path) => Engine::open(&path, callback),
            transfers::Source::Stream(url) => Engine::stream(&url, callback),
        };
        let engine = match engine {
            Ok(e) => e,
            Err(_) if remote && self.preview(id, false) => return,
            Err(e) => {
                self.failed(&e);
                return;
            }
        };
        if save && let Some(path) = self.replay_key(id) {
            audio_cache::capture(&engine, path);
        }
        let latency = self.sound.latency.clone();
        let start = self.sound.started.get();
        engine.first_buffer(move || {
            if let Ok(mut sample) = latency.lock() {
                *sample = Some((route, start.elapsed().as_millis()));
            }
        });
        let settings = self.sound.settings.get();
        self.sound.counted.set(false);
        self.sound.fade_ms.set(settings.fade_seconds as u64 * 1000);
        engine.apply_eq(settings);
        engine.volume(if settings.fade_seconds > 0 {
            0.
        } else {
            self.volume.get() as f64 / 100.
        });
        if let Err(e) = engine.set_playing(!self.preparing()) {
            if remote && self.preview(id, false) {
                self.sound.unload();
                return;
            }
            self.failed(&e);
            return;
        }
        self.sound.engine.replace(Some(engine));
        self.sound.route.set(Some(route));
        self.update_route_label();
        if !remote && self.player.borrow().queue.position_ms > 0 && !self.preparing() {
            let ms = self.player.borrow().queue.position_ms;
            if !self.seek_audio(ms) {
                self.notify("No se pudo recuperar el punto de reproducción.");
            }
        }
        self.sync_visualizer();
        if !self.preparing() {
            self.sync_fade();
        }
    }

    pub(super) fn resume_audio(self: &Rc<Self>) {
        let playing = self.player.borrow().playing;
        if self.sound.engine.borrow().is_none() {
            if playing {
                self.load_audio();
            }
            return;
        }
        let result = self
            .sound
            .engine
            .borrow()
            .as_ref()
            .unwrap()
            .set_playing(playing);
        if let Err(e) = result {
            self.failed(&e);
        } else if !playing {
            self.sound.stop_fade();
            self.poll_audio();
            self.finish_listen(false);
            self.flush_plays();
        } else {
            self.sync_fade();
        }
        self.sync_visualizer();
    }

    pub(super) fn poll_audio(self: &Rc<Self>) {
        let engine = self.sound.engine.borrow();
        let Some(engine) = engine.as_ref() else {
            return;
        };
        let duration = engine.duration();
        let position = engine.position();
        let mut changed = false;
        let mut redraw = true;
        {
            let mut p = self.player.borrow_mut();
            if let Some(ms) = duration
                && p.duration_ms != Some(ms)
            {
                p.duration_ms = Some(ms);
                changed = true;
                if let Some(id) = p.current() {
                    self.catalog.borrow_mut().media[id].seconds = (ms + 500) / 1000;
                }
                if let Some(bar) = self.transport.borrow().as_ref() {
                    bar.seek.set_sensitive(true);
                }
            }
            if let Some(ms) = position {
                // Software compositors can repaint the entire playlist even for
                // a one-pixel slider movement. Keep MPRIS at the audio cadence;
                // coalesce only passive GTK updates, never a seek or pause.
                if p.playing
                    && self.software_renderer()
                    && !self
                        .footer
                        .state_flags()
                        .contains(gtk::StateFlags::PRELIGHT)
                {
                    redraw = p.queue.position_ms / 500 != ms / 500;
                }
                p.queue.position_ms = ms;
                if ms > 0
                    && !self.sound.counted.replace(true)
                    && let Some(id) = p.current()
                {
                    self.catalog.borrow_mut().media[id].plays += 1;
                    self.track_notification(id);
                }
            }
        }
        if let Some(ms) = position {
            self.report_progress(ms);
            self.preload_next(ms);
        }
        if changed {
            self.changed(&["Metadata", "CanSeek"]);
        }
        if changed || redraw {
            self.update_time();
        }
    }

    pub(super) fn seek_audio(&self, target: u64) -> bool {
        let engine = self.sound.engine.borrow();
        let Some(engine) = engine.as_ref() else {
            return false;
        };
        engine.seek(target).is_ok()
    }

    // Independent of the widget frame clock (including when minimized).
    fn sync_fade(self: &Rc<Self>) {
        if self.sound.fade_ms.get() == 0 || self.sound.fade_timer.borrow().is_some() {
            return;
        }
        let weak = Rc::downgrade(self);
        let timer = glib::timeout_add_local(Duration::from_millis(33), move || {
            let Some(s) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            s.apply_gain();
            if s.sound.fade_ms.get() == 0 {
                s.sound.fade_timer.take();
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        self.sound.fade_timer.replace(Some(timer));
    }

    pub(super) fn apply_gain(&self) {
        if let Some(engine) = self.sound.engine.borrow().as_ref() {
            let ms = self.sound.fade_ms.get();
            let elapsed = engine
                .position()
                .unwrap_or(self.player.borrow().queue.position_ms);
            let ramp = if elapsed >= ms {
                self.sound.fade_ms.set(0);
                1.
            } else {
                elapsed as f64 / ms as f64
            };
            engine.volume(ramp * self.volume.get() as f64 / 100.);
        }
    }

    fn configure(&self, settings: Settings) {
        self.sound.dirty.set(true);
        self.sound.settings.set(settings);
        if let Some(engine) = self.sound.engine.borrow().as_ref() {
            engine.apply_eq(settings);
        }
    }

    pub fn audio_settings(self: &Rc<Self>, content: &gtk::Box) {
        content.append(&heading("Reproducción", 2));
        content.append(&label("Audio local · GStreamer y PipeWire", "secondary"));
        let cfg = self.sound.settings.get();
        let line = views::setting_row(
            "Entrada gradual",
            "Al cambiar de pista, aumenta el volumen poco a poco",
        );
        let seconds = gtk::SpinButton::with_range(0., 8., 1.);
        seconds.add_css_class("fade-seconds");
        seconds.set_value(cfg.fade_seconds as f64);
        seconds.update_property(&[Property::Label("Entrada gradual en segundos")]);
        let weak = Rc::downgrade(self);
        seconds.connect_value_changed(move |v| {
            if let Some(s) = weak.upgrade() {
                let mut cfg = s.sound.settings.get();
                cfg.fade_seconds = v.value_as_int() as u32;
                s.configure(cfg);
            }
        });
        line.append(&seconds);
        line.append(&label("s", "secondary"));
        content.append(&line);
        let enabled = ui::switch("Ecualizador");
        enabled.add_css_class("equalizer-toggle");
        enabled.set_active(cfg.enabled);
        let head = views::setting_row("Ecualizador", "Ajusta los graves, medios y agudos");
        head.append(&enabled);
        content.append(&head);
        if audio::init().is_err() || gst::ElementFactory::find("equalizer-nbands").is_none() {
            enabled.set_sensitive(false);
            content.append(&label(
                "Instala gst-plugins-good para activar el ecualizador.",
                "secondary",
            ));
            return;
        }
        let mut names: Vec<_> = audio::PRESETS.iter().map(|p| p.0).collect();
        names.push("Personalizado");
        let preset = gtk::DropDown::from_strings(&names);
        preset.update_property(&[Property::Label("Preajuste del ecualizador")]);
        preset.set_selected(
            audio::PRESETS
                .iter()
                .position(|(_, g)| g.map(f64::from) == cfg.gains)
                .unwrap_or(7) as u32,
        );
        content.append(&preset);
        let curve = gtk::DrawingArea::builder()
            .content_height(78)
            .hexpand(true)
            .css_classes(["eq-curve"])
            .build();
        curve.set_accessible_role(gtk::AccessibleRole::Presentation);
        let weak = Rc::downgrade(self);
        curve.set_draw_func(move |_, cr, w, h| {
            let Some(s) = weak.upgrade() else { return };
            let gains = s.sound.settings.get().gains;
            let (w, h) = (w as f64, h as f64);
            let xy = |i: usize| ((i as f64 + 0.5) * w / 6., h * 0.5 - gains[i] * h / 28.);
            cr.set_source_rgba(0.48, 0.46, 0.6, 0.45);
            cr.set_line_width(1.);
            cr.move_to(0., h / 2.);
            cr.line_to(w, h / 2.);
            let _ = cr.stroke();
            cr.set_source_rgb(0.49, 0.36, 1.);
            cr.set_line_width(2.);
            cr.move_to(0., xy(0).1);
            for i in 0..6 {
                let (x, y) = xy(i);
                let last = xy(i.saturating_sub(1)).1;
                cr.curve_to(x - w / 12., last, x - w / 12., y, x, y);
            }
            cr.line_to(w, xy(5).1);
            let _ = cr.stroke();
            for i in 0..6 {
                let (x, y) = xy(i);
                cr.arc(x, y, 3., 0., std::f64::consts::TAU);
                let _ = cr.fill();
            }
        });
        curve.set_visible(cfg.enabled);
        enabled.connect_active_notify(glib::clone!(
            #[weak]
            curve,
            move |v| curve.set_visible(v.is_active())
        ));
        content.append(&curve);
        let eq = row(4);
        eq.set_homogeneous(true);
        eq.add_css_class("eq");
        eq.set_sensitive(cfg.enabled);
        preset.set_sensitive(cfg.enabled);
        let weak = Rc::downgrade(self);
        enabled.connect_active_notify(glib::clone!(
            #[weak]
            eq,
            #[weak]
            preset,
            move |v| {
                let Some(s) = weak.upgrade() else {
                    return;
                };
                let mut cfg = s.sound.settings.get();
                cfg.enabled = v.is_active();
                eq.set_sensitive(cfg.enabled);
                preset.set_sensitive(cfg.enabled);
                s.configure(cfg);
            }
        ));
        let mut sliders = Vec::new();
        let changing = Rc::new(Cell::new(false));
        for (i, freq) in audio::BANDS.iter().enumerate() {
            let band = column(6);
            let scale = gtk::Scale::with_range(gtk::Orientation::Vertical, -12., 12., 0.5);
            scale.set_inverted(true);
            scale.set_height_request(146);
            scale.set_halign(Align::Center);
            scale.set_value(cfg.gains[i]);
            scale.connect_value_changed(glib::clone!(
                #[weak]
                curve,
                move |_| curve.queue_draw()
            ));
            scale.set_draw_value(true);
            scale.set_digits(1);
            scale.update_property(&[Property::Label(&format!("{freq} Hz, ganancia en dB"))]);
            let weak = Rc::downgrade(self);
            scale.connect_value_changed(glib::clone!(
                #[weak]
                preset,
                #[strong]
                changing,
                move |v| {
                    if changing.get() {
                        return;
                    }
                    if let Some(s) = weak.upgrade() {
                        let mut cfg = s.sound.settings.get();
                        cfg.gains[i] = v.value();
                        s.configure(cfg);
                        preset.set_selected(7);
                    }
                }
            ));
            band.append(&scale);
            sliders.push(scale);
            let caption = label(&format!("{freq} Hz"), "mono");
            caption.set_xalign(0.5);
            band.append(&caption);
            eq.append(&band);
        }
        let weak = Rc::downgrade(self);
        preset.connect_selected_notify(move |v| {
            if let Some(s) = weak.upgrade()
                && v.selected() < 7
            {
                let mut cfg = s.sound.settings.get();
                cfg.preset(v.selected() as usize);
                changing.set(true);
                for (slider, gain) in sliders.iter().zip(cfg.gains) {
                    slider.set_value(gain);
                }
                changing.set(false);
                s.configure(cfg);
            }
        });
        content.append(&eq);
    }
}
