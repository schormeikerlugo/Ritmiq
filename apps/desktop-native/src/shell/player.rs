use super::*;
use jam::Command;
use std::time::{Duration, Instant};

pub(super) struct Transport {
    left: gtk::Box,
    progress: gtk::Box,
    metadata: gtk::Button,
    current: Cell<Option<usize>>,
    play: gtk::Button,
    favorite: gtk::Button,
    save: gtk::Button,
    share: gtk::Button,
    pub(super) seek: gtk::Scale,
    elapsed: gtk::Label,
    duration: gtk::Label,
    volume: gtk::Scale,
    mute: gtk::Button,
    shuffle: gtk::Button,
    repeat: gtk::Button,
    lyrics: gtk::Button,
    queue: gtk::Button,
    count: gtk::Label,
}

fn toggle(button: &gtk::Button, active: bool) {
    if active {
        button.add_css_class("on")
    } else {
        button.remove_css_class("on")
    }
    button.update_state(&[gtk::accessible::State::Pressed(if active {
        gtk::AccessibleTristate::True
    } else {
        gtk::AccessibleTristate::False
    })]);
}

impl Shell {
    fn attach_vinyl(&self, info: &gtk::Box, cover: &gtk::Image, size: i32) {
        if self.software_renderer() {
            let disc = Self::vinyl(&self.root, &self.footer, cover, size);
            info.remove(cover);
            info.prepend(&disc);
        } else {
            cover.add_css_class("vinyl");
        }
    }

    // At 56 px a 16-second turn moves the rim by only 11 pixels/second.
    // Rasterize once at the display scale instead of repainting an SVG at
    // the monitor's refresh rate. Reuse the audio clock while playing.
    fn vinyl(
        root: &gtk::Overlay,
        footer: &gtk::Box,
        image: &gtk::Image,
        size: i32,
    ) -> gtk::DrawingArea {
        let disc = gtk::DrawingArea::builder()
            .content_width(size)
            .content_height(size)
            .halign(Align::Center)
            .valign(Align::Center)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let art = image.paintable().unwrap();
        let cached: RefCell<Option<gtk::cairo::ImageSurface>> = RefCell::default();
        let footer = footer.downgrade();
        let root = root.downgrade();
        let elapsed = Cell::new(Duration::ZERO);
        let last = Cell::new(None::<Instant>);
        disc.set_draw_func(move |disc, cr, w, h| {
            use gtk::cairo::{Context, Format, ImageSurface};
            let scale = disc.scale_factor();
            let pixels = w * scale;
            let mut slot = cached.borrow_mut();
            if slot.as_ref().is_none_or(|s| s.width() != pixels) {
                let snapshot = gtk::Snapshot::new();
                art.snapshot(&snapshot, pixels as f64, pixels as f64);
                let Some(node) = snapshot.to_node() else {
                    return;
                };
                let Ok(surface) = ImageSurface::create(Format::ARgb32, pixels, pixels) else {
                    return;
                };
                let Ok(ctx) = Context::new(&surface) else {
                    return;
                };
                node.draw(&ctx);
                surface.set_device_scale(scale.into(), scale.into());
                slot.replace(surface);
            }
            let motion = root.upgrade().is_some_and(|r| r.has_css_class("motion"));
            let playing = footer.upgrade().is_some_and(|b| b.has_css_class("playing"));
            let now = Instant::now();
            if let Some(previous) = last.replace((playing && motion).then_some(now)) {
                elapsed.set(elapsed.get() + now.duration_since(previous));
            }
            let radius = f64::from(w.min(h)) / 2.;
            cr.translate(radius, radius);
            cr.arc(0., 0., radius, 0., std::f64::consts::TAU);
            cr.clip();
            if motion {
                cr.rotate(elapsed.get().as_secs_f64() * std::f64::consts::TAU / 16.);
            }
            if cr
                .set_source_surface(slot.as_ref().unwrap(), -radius, -radius)
                .is_ok()
            {
                let _ = cr.paint();
            }
        });
        disc
    }

    pub fn play(self: &Rc<Self>, ids: Vec<usize>, index: usize) {
        if self.on_tv() {
            if let Some(&id) = ids.get(index) {
                let track = self.catalog.borrow().shared(id);
                self.tv_track(track);
            }
            return;
        }
        if ids
            .iter()
            .any(|&id| id >= self.catalog.borrow().media.len())
        {
            return;
        }
        self.change_player(move |p| p.play(ids, index));
    }

    pub fn toggle_play(self: &Rc<Self>) {
        if let Some(tv) = self.tv_display() {
            if !tv.connected {
                self.notify("Esperando la conexión con la TV…");
            } else if tv.track.is_none() && !tv.playing {
                let track = self
                    .position()
                    .0
                    .and_then(|id| self.catalog.borrow().shared(id));
                if track.is_some() {
                    self.tv_track(track)
                } else {
                    self.notify("Elige una canción para reproducir en la TV.");
                }
            } else {
                self.tv_control(if tv.playing {
                    Command::Pause
                } else {
                    Command::Play
                });
            }
            return;
        }
        if self.jam_locked() {
            self.notify("El anfitrión controla la reproducción.");
            return;
        }
        if self.player.borrow().current().is_none() {
            let tracks = match &*self.view.borrow() {
                View::Playlist(_)
                | View::Album(..)
                | View::Artist(_)
                | View::Downloads
                | View::Library
                    if !self.song_rows.borrow().is_empty() =>
                {
                    self.visible_songs()
                }
                View::Playlist(_) | View::Downloads => Vec::new(),
                View::Search(q) => self.catalog.borrow().matches(q),
                _ => self.catalog.borrow().songs(&Browser::default()),
            };
            if !self.demo && tracks.is_empty() {
                self.choose_files();
            } else {
                self.play(tracks, 0);
            }
        } else {
            self.player.borrow_mut().toggle();
            if !self.demo {
                self.resume_audio();
            }
            self.update_transport();
            self.sync_clock();
            self.jam_control(if self.position().2 { "play" } else { "pause" }, None);
        }
    }

    fn sync_clock(self: &Rc<Self>) {
        if !self.player.borrow().playing {
            self.stop_clock();
            return;
        }
        if self.clock.borrow().is_some() {
            return;
        }
        let weak = Rc::downgrade(self);
        let mut last = Instant::now();
        let id = glib::timeout_add_local(Duration::from_millis(250), move || {
            let Some(s) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !s.demo {
                s.poll_audio();
                return glib::ControlFlow::Continue;
            }
            let now = Instant::now();
            let elapsed = now.duration_since(last).as_millis() as u64;
            last = now;
            let before = s.player.borrow().position();
            let ended = s.player.borrow_mut().tick(elapsed, glib::random_int());
            if ended {
                s.highlight();
                s.draw_panels();
                s.update_transport();
            } else if s.player.borrow().position() != before {
                s.update_time();
            }
            if s.player.borrow().playing {
                glib::ControlFlow::Continue
            } else {
                s.clock.take();
                glib::ControlFlow::Break
            }
        });
        self.clock.replace(Some(id));
    }

    pub fn stop_clock(&self) {
        self.finish_listen(false);
        self.listening.stop();
        if let Some(id) = self.clock.take() {
            id.remove();
        }
    }

    pub(super) fn skip(self: &Rc<Self>, next: bool) {
        if self.on_tv() {
            self.tv_control(if next {
                Command::Next
            } else {
                Command::Previous
            });
        } else if next {
            self.change_player(|p| p.next(glib::random_int(), false));
        } else {
            self.change_player(Player::previous);
        }
    }

    pub(super) fn change_player(self: &Rc<Self>, apply: impl FnOnce(&mut Player)) {
        if self.on_tv() {
            self.notify("La cola personal está en pausa. Usa Jam para proponer canciones a la TV.");
            return;
        }
        if self.jam_locked() {
            self.notify("El anfitrión controla la reproducción.");
            return;
        }
        let revision = self.player.borrow().revision;
        apply(&mut self.player.borrow_mut());
        if !self.demo && revision != self.player.borrow().revision {
            self.jam_track();
            self.load_audio();
        }
        if !self.demo && self.player.borrow().duration_ms.is_none() {
            let mut p = self.player.borrow_mut();
            p.duration_ms = p
                .current()
                .map(|id| self.catalog.borrow().media[id].seconds * 1000);
        }
        self.highlight();
        self.draw_panels();
        self.update_transport();
        self.sync_clock();
    }

    pub fn seek(&self, seconds: u64) {
        self.seek_ms(seconds.saturating_mul(1000));
    }
    pub(super) fn seek_ms(&self, ms: u64) {
        if let Some(tv) = self.tv_display() {
            if tv.duration > 0 {
                self.tv_control(Command::Seek(ms.min(tv.duration) as f64 / 1000.));
            }
            return;
        }
        if self.jam_locked() {
            return;
        }
        let max = self.player.borrow().duration() * 1000;
        let target = ms.min(self.player.borrow().duration_ms.unwrap_or(max));
        if !self.demo && !self.seek_audio(target) {
            return;
        }
        self.report_seek();
        self.player.borrow_mut().queue.position_ms = target;
        self.update_time();
        self.seeked(target);
        self.jam_control("seek", Some(target as f64 / 1000.));
    }

    pub fn set_volume(&self, volume: i32) {
        let volume = volume.clamp(0, 100);
        if self.on_tv() {
            self.tv_control(Command::Volume(volume));
            return;
        }
        if volume > 0 {
            self.unmuted.set(volume);
        }
        let old = self.volume.replace(volume);
        if !self.demo {
            self.apply_gain();
        }
        if old != volume {
            self.changed(&["Volume"]);
        }
        if let Some(bar) = self.transport.borrow().as_ref() {
            bar.volume.set_value(volume as f64);
            if (old == 0) != (volume == 0) {
                bar.mute.set_child(Some(
                    &if volume == 0 {
                        Icon::VolumeX
                    } else {
                        Icon::Volume2
                    }
                    .image(16),
                ));
                name(
                    &bar.mute,
                    if volume == 0 {
                        "Restaurar volumen"
                    } else {
                        "Silenciar"
                    },
                );
            }
        }
    }

    pub fn mute(&self) {
        self.set_volume(if self.output_volume() == 0 {
            self.restore_volume()
        } else {
            0
        });
    }

    pub fn position(&self) -> (Option<usize>, u64, bool) {
        let p = self.player.borrow();
        (p.current(), p.position(), p.playing)
    }

    fn control(
        self: &Rc<Self>,
        icon: Icon,
        title: &str,
        f: impl Fn(&Rc<Self>) + 'static,
    ) -> gtk::Button {
        let b = ui::icon_button(icon, title);
        self.click(&b, f);
        b
    }

    pub(super) fn build_transport(self: &Rc<Self>) {
        let compact = self.layout.get().compact;
        let (width, height) = self.dimensions.get();
        let narrow = width < 1080;
        clear(&self.footer);
        self.footer.set_height_request(player_height(height));
        if compact {
            self.footer.add_css_class("compact");
        } else {
            self.footer.remove_css_class("compact");
        }
        let left = row(4);
        let metadata = gtk::Button::builder()
            .hexpand(true)
            .css_classes(["metadata"])
            .build();
        self.click(&metadata, |s| s.toggle_panel(Panel::Artist));
        let favorite = self.control(Icon::Heart, "Añadir a favoritas", |s| {
            let id = s.player.borrow().current();
            if let Some(id) = id {
                s.toggle_member(0, id);
            }
        });
        let save = self.control(Icon::Plus, "Guardar en playlist", |s| {
            let id = s.player.borrow().current();
            if let Some(id) = id {
                s.navigate(View::Save(vec![id]));
            }
        });
        let share = self.control(Icon::Share2, "Compartir con un amigo", |s| {
            if s.demo {
                s.navigate(View::Friends)
            } else if let Some(id) = s.position().0 {
                s.navigate(View::ShareTrack(id));
            }
        });
        left.append(&metadata);
        left.append(&favorite);
        left.append(&save);
        left.append(&share);
        let controls = row(12);
        controls.set_halign(Align::Center);
        let shuffle = self.control(Icon::Shuffle, "Aleatorio", |s| {
            s.player.borrow_mut().queue.shuffle ^= 1;
            s.update_transport();
        });
        let previous = self.control(Icon::SkipBack, "Anterior", |s| s.skip(false));
        previous.set_child(Some(&Icon::SkipBack.filled(18)));
        let play = self.control(Icon::Play, "Reproducir", |s| s.toggle_play());
        play.add_css_class("play");
        let next = self.control(Icon::SkipForward, "Siguiente", |s| s.skip(true));
        next.set_child(Some(&Icon::SkipForward.filled(18)));
        let repeat = self.control(Icon::Repeat, "Repetir", |s| {
            let mode = s.player.borrow().queue.repeat_mode;
            s.player.borrow_mut().queue.repeat_mode = (mode + 1) % 3;
            s.update_transport();
        });
        for b in [&shuffle, &previous, &play, &next, &repeat] {
            controls.append(b);
        }
        let timeline = row(12);
        timeline.set_valign(Align::Center);
        let seek = ui::slider("Posición de la canción", 0.0);
        seek.add_css_class("seek");
        seek.set_hexpand(true);
        seek.set_width_request(60);
        let elapsed = label("0:00", "time");
        let duration = label("0:00", "time");
        elapsed.set_xalign(1.0);
        timeline.append(&elapsed);
        timeline.append(&seek);
        timeline.append(&duration);
        elapsed.set_visible(!compact);
        duration.set_visible(!compact);
        let weak = Rc::downgrade(self);
        seek.connect_value_changed(move |scale| {
            if let Some(s) = weak.upgrade()
                && !s.updating.get()
            {
                s.seek_ms((scale.value() * 1000.).round() as u64);
            }
        });
        let right = row(if narrow { 8 } else { 12 });
        right.set_valign(Align::Center);
        let lyrics = self.control(Icon::Music2, "Mostrar letra", |s| {
            s.toggle_panel(Panel::Lyrics)
        });
        let jam = self.control(Icon::Users, "Jam con amigos", |s| {
            s.navigate(if s.demo { View::Friends } else { View::Jam })
        });
        let queue = self.control(Icon::ListMusic, "Abrir cola", |s| {
            s.toggle_panel(Panel::Queue)
        });
        let badge = gtk::Overlay::new();
        badge.set_child(Some(&queue));
        let count = label("", "queue-count");
        count.set_can_target(false);
        count.set_halign(Align::End);
        count.set_valign(Align::Start);
        badge.add_overlay(&count);
        let mute = self.control(Icon::Volume2, "Silenciar", |s| s.mute());
        mute.add_css_class("mute");
        mute.set_child(Some(
            &if self.volume.get() == 0 {
                Icon::VolumeX
            } else {
                Icon::Volume2
            }
            .image(16),
        ));
        let volume = ui::slider("Volumen", self.volume.get() as f64);
        volume.add_css_class("volume");
        volume.set_width_request(100);
        volume.set_valign(Align::Center);
        let weak = Rc::downgrade(self);
        volume.connect_value_changed(move |v| {
            if let Some(s) = weak.upgrade()
                && !s.updating.get()
            {
                s.set_volume(v.value().round() as i32)
            }
        });
        right.append(&lyrics);
        if self.demo || self.connected() {
            right.append(&jam);
        }
        right.append(&badge);
        right.append(&mute);
        right.append(&volume);
        let progress;
        left.set_hexpand(false);
        if compact {
            progress = timeline.clone();
            timeline.set_hexpand(false);
            let line = row(12);
            line.set_hexpand(true);
            line.append(&left);
            line.append(&controls);
            line.append(&timeline);
            let space = row(0);
            space.set_hexpand(true);
            line.append(&space);
            line.append(&right);
            self.footer.append(&line);
        } else {
            let center = column(8);
            progress = center.clone();
            center.set_hexpand(false);
            center.set_valign(Align::Center);
            center.append(&controls);
            center.append(&timeline);
            left.set_halign(Align::Start);
            let line = gtk::CenterBox::new();
            line.set_hexpand(true);
            line.set_start_widget(Some(&left));
            line.set_center_widget(Some(&center));
            line.set_end_widget(Some(&right));
            self.footer.append(&line);
        }
        self.transport.replace(Some(Transport {
            left,
            progress,
            metadata,
            current: Cell::new(Some(usize::MAX)),
            play,
            favorite,
            save,
            share,
            seek,
            elapsed,
            duration,
            volume,
            mute,
            shuffle,
            repeat,
            lyrics,
            queue,
            count,
        }));
    }

    pub(super) fn size_transport(&self, width: i32) {
        let bars = self.transport.borrow();
        let Some(bar) = bars.as_ref() else { return };
        let compact = self.layout.get().compact;
        let left = ((width - 48) * 22 / 100).clamp(170, 452);
        bar.left.set_width_request(if compact && width < 1080 {
            left - 12
        } else {
            left
        });
        // Reserve the actual requisition of the controls (including their
        // padding and spacing) before allocating the elastic progress bar.
        bar.progress.set_width_request(-1);
        let min = |widget: &gtk::Box| widget.measure(gtk::Orientation::Horizontal, -1).0;
        let available = width - 2 * GAP - min(&self.footer) + min(&bar.progress);
        let ideal = if compact {
            600
        } else {
            (width - 552).clamp(300, 600)
        };
        bar.progress.set_width_request(ideal.min(available).max(0));
    }

    pub(super) fn update_transport(&self) {
        self.sync_playlist_play();
        let bars = self.transport.borrow();
        let Some(bar) = bars.as_ref() else { return };
        let p = self.player.borrow();
        let current = p.current();
        let tv = self.tv_display();
        let playing = tv.as_ref().map_or(p.playing, |t| t.playing);
        let ready = tv.as_ref().is_none_or(|t| t.connected);
        for b in [&bar.shuffle, &bar.repeat, &bar.queue] {
            b.set_sensitive(tv.is_none());
        }
        bar.play.set_sensitive(ready);
        bar.volume.set_sensitive(ready);
        bar.mute.set_sensitive(ready);
        if tv.is_some() || bar.current.get() == Some(usize::MAX) {
            let volume = self.output_volume();
            self.updating.set(true);
            bar.volume.set_value(volume as f64);
            self.updating.set(false);
            bar.mute.set_child(Some(
                &if volume == 0 {
                    Icon::VolumeX
                } else {
                    Icon::Volume2
                }
                .image(16),
            ));
            name(
                &bar.mute,
                if volume == 0 {
                    "Restaurar volumen"
                } else {
                    "Silenciar"
                },
            );
            self.changed(&["Volume"]);
        }
        if let Some(tv) = &tv {
            bar.current.set(Some(usize::MAX));
            let title = tv
                .track
                .as_ref()
                .map_or("Elige una canción", |t| t.title.as_str());
            let sub = if tv.connected {
                "Mando de TV"
            } else {
                "Conectando a la TV…"
            };
            let info = row(10);
            info.append(&Icon::Tv.image(22));
            let labels = column(2);
            labels.append(&text(title, "track-title"));
            labels.append(&text(sub, "secondary"));
            info.append(&labels);
            bar.metadata.set_child(Some(&info));
            name(&bar.metadata, &format!("{sub}: {title}"));
        } else if bar.current.replace(current) != current {
            let size = if self.layout.get().compact { 40 } else { 56 };
            if let Some(id) = current {
                let info = self.track(id, size);
                // A placeholder is not a record sleeve. Rotating it keeps the
                // frame clock running even for an otherwise static library.
                let cover = info.first_child().and_downcast::<gtk::Image>().unwrap();
                if self.catalog.borrow().media[id].art.is_some() {
                    self.attach_vinyl(&info, &cover, size);
                } else if self.catalog.borrow().cloud.tracks.contains_key(&id) {
                    // The initial paintable is a placeholder until Cortex replies.
                    // On the accelerated path GTK can rotate the texture directly.
                    if self.software_renderer() {
                        let footer = self.footer.clone();
                        let root = self.root.clone();
                        cover.connect_paintable_notify(glib::clone!(
                            #[weak]
                            info,
                            #[weak]
                            footer,
                            #[weak]
                            root,
                            move |image| {
                                if image.paintable().is_some_and(|p| p.is::<gdk::Texture>()) {
                                    glib::idle_add_local_once(glib::clone!(
                                        #[weak]
                                        info,
                                        #[weak]
                                        footer,
                                        #[weak]
                                        root,
                                        #[weak]
                                        image,
                                        move || {
                                            if image.parent().as_ref() == Some(info.upcast_ref()) {
                                                let disc =
                                                    Self::vinyl(&root, &footer, &image, size);
                                                info.remove(&image);
                                                info.prepend(&disc);
                                            }
                                        }
                                    ));
                                }
                            }
                        ));
                    } else {
                        cover.connect_paintable_notify(|image| {
                            if image.paintable().is_some_and(|p| p.is::<gdk::Texture>()) {
                                image.add_css_class("vinyl");
                            }
                        });
                    }
                }
                bar.metadata.set_child(Some(&info));
                name(
                    &bar.metadata,
                    &format!(
                        "Ahora suena: {} · Ver artista y visualizador",
                        self.catalog.borrow().media[id].title
                    ),
                );
            } else {
                let info = row(12);
                let art = Icon::Music.image(18);
                art.set_size_request(size, size);
                art.set_valign(Align::Center);
                art.add_css_class("blank");
                info.append(&art);
                let meta = column(2);
                meta.set_valign(Align::Center);
                meta.append(&text("Nada en reproducción", "track-title"));
                meta.append(&text("—", "secondary"));
                info.append(&meta);
                bar.metadata.set_child(Some(&info));
                name(&bar.metadata, "Reproductor");
            }
        }
        let has = current.is_some() && tv.is_none();
        bar.metadata.set_sensitive(has);
        bar.lyrics.set_sensitive(has);
        bar.seek.set_sensitive(tv.as_ref().map_or(
            has && p.duration() > 0 && (self.demo || self.sound.loaded()),
            |t| t.connected && t.duration > 0,
        ));
        bar.favorite.set_visible(has);
        bar.save.set_visible(has);
        bar.share.set_visible(
            has && self.dimensions.get().0 >= 1080
                && (self.demo
                    || current.is_some_and(|id| self.catalog.borrow().shared(id).is_some())),
        );
        let liked = current.is_some_and(|id| self.catalog.borrow().liked(id));
        if liked && !bar.favorite.has_css_class("on") {
            bar.favorite.add_css_class("favorite-pop");
        }
        if !liked {
            bar.favorite.remove_css_class("favorite-pop");
        }
        toggle(&bar.favorite, liked);
        name(
            &bar.favorite,
            if liked {
                "Quitar de favoritas"
            } else {
                "Añadir a favoritas"
            },
        );
        bar.favorite.set_child(Some(&if liked {
            Icon::Heart.filled(18)
        } else {
            Icon::Heart.image(18)
        }));
        if playing {
            self.footer.add_css_class("playing")
        } else {
            self.footer.remove_css_class("playing")
        }
        if p.playing && !self.demo && !self.sound.loaded() {
            self.footer.add_css_class("preparing");
        } else {
            self.footer.remove_css_class("preparing");
        }
        bar.play.set_child(Some(
            &if playing { Icon::Pause } else { Icon::Play }.filled(18),
        ));
        name(&bar.play, if playing { "Pausar" } else { "Reproducir" });
        toggle(&bar.shuffle, p.queue.shuffle != 0);
        toggle(&bar.repeat, p.queue.repeat_mode != 0);
        name(
            &bar.repeat,
            ["Repetir", "Repetir cola", "Repetir canción"][p.queue.repeat_mode as usize],
        );
        bar.repeat.set_child(Some(
            &if p.queue.repeat_mode == 2 {
                Icon::Repeat1
            } else {
                Icon::Repeat
            }
            .image(18),
        ));
        let layout = self.layout.get();
        toggle(&bar.lyrics, layout.detail == Some(Panel::Lyrics));
        toggle(&bar.queue, layout.queue);
        name(
            &bar.queue,
            if layout.queue {
                "Cerrar cola"
            } else {
                "Abrir cola"
            },
        );
        name(
            &bar.lyrics,
            if layout.detail == Some(Panel::Lyrics) {
                "Ocultar letra"
            } else {
                "Mostrar letra"
            },
        );
        bar.count.set_visible(has);
        bar.count.set_text(&p.queue.count.to_string());
        self.update_time();
        self.changed(&[
            "PlaybackStatus",
            "Metadata",
            "Shuffle",
            "LoopStatus",
            "CanPlay",
            "CanPause",
            "CanSeek",
            "CanGoPrevious",
            "CanGoNext",
        ]);
    }

    pub(super) fn update_time(&self) {
        let bars = self.transport.borrow();
        let Some(bar) = bars.as_ref() else { return };
        let p = self.player.borrow();
        self.updating.set(true);
        if self.root.has_css_class("motion")
            && let Some(disc) = bar
                .metadata
                .child()
                .and_then(|b| b.first_child())
                .and_downcast::<gtk::DrawingArea>()
        {
            disc.queue_draw();
        }
        let tv = self.tv_display();
        let duration = tv.as_ref().map_or_else(
            || p.duration_ms.unwrap_or_else(|| p.duration() * 1000),
            |t| t.duration,
        );
        let ms = tv.as_ref().map_or(p.queue.position_ms, |t| t.ms);
        let upper = if duration == 0 {
            1.
        } else {
            duration as f64 / 1000.
        };
        if bar.seek.adjustment().upper() != upper {
            bar.seek.set_range(0.0, upper);
        }
        bar.seek.set_value(ms as f64 / 1000.);
        for (widget, seconds) in [
            (&bar.elapsed, ms / 1000),
            (&bar.duration, (duration + 500) / 1000),
        ] {
            let caption = model::time(seconds);
            if widget.text() != caption {
                widget.set_text(&caption);
            }
        }
        self.updating.set(false);
        if tv.is_none() {
            self.highlight_lyric(p.queue.position_ms);
        }
    }

    pub(super) fn center_line(&self, b: &gtk::Button) {
        if let Some(scroll) = b
            .ancestor(gtk::ScrolledWindow::static_type())
            .and_downcast::<gtk::ScrolledWindow>()
            && let Some(parent) = b.parent()
            && let Some(bounds) = b.compute_bounds(&parent)
        {
            let adj = scroll.vadjustment();
            adj.set_value(bounds.y() as f64 - adj.page_size() / 2.0 + 20.0);
        }
    }
}
