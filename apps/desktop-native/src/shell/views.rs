use super::*;
use ui::{Size, Variant};

impl Shell {
    pub(super) fn dialog_view(&self) -> bool {
        matches!(
            *self.view.borrow(),
            View::Jam
                | View::ShareTrack(_)
                | View::ShareList(_)
                | View::Help
                | View::Welcome(_)
                | View::Award { .. }
        )
    }

    fn show_dialog(self: &Rc<Self>, content: &gtk::Box, reset: bool) {
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(content));
        let close = if matches!(*self.view.borrow(), View::Welcome(_)) {
            let skip = gtk::Button::with_label("SALTAR");
            skip.add_css_class("skip-guide");
            name(&skip, "Saltar tutorial");
            skip
        } else {
            ui::icon_button(Icon::X, "Cerrar")
        };
        close.set_halign(Align::End);
        close.set_valign(Align::Start);
        close.add_css_class("dismiss");
        self.click(&close, |s| s.back());
        overlay.add_overlay(&close);
        let width = match *self.view.borrow() {
            View::Welcome(_) => 420,
            View::Award { .. } => 440,
            View::Jam => 480,
            View::Help => 460,
            _ => 410,
        };
        self.modal_body.set_width_request(width);
        self.modal_body
            .update_property(&[Property::Label(match *self.view.borrow() {
                View::Welcome(_) => "Guía de Ritmiq",
                View::Award { .. } => "Trofeo conseguido",
                View::Jam => "Jam",
                View::Help => "Atajos de teclado",
                _ => "Compartir con amigo",
            })]);
        let previous = self.modal_body.vadjustment().value();
        self.modal_body.set_child(Some(&overlay));
        self.modal_body
            .vadjustment()
            .set_value(if reset { 0. } else { previous });
        self.frame.set_sensitive(false);
        self.frame.add_css_class("dimmed");
        self.modal.set_visible(true);
        if reset {
            if matches!(*self.view.borrow(), View::Welcome(_) | View::Award { .. }) {
                if let Some(last) = content.last_child() {
                    if last.has_css_class("guide-next") {
                        last.grab_focus();
                    } else if let Some(next) = last.last_child() {
                        next.grab_focus();
                    }
                }
            } else {
                close.grab_focus();
            }
        }
    }

    pub(super) fn page(self: &Rc<Self>, reset: bool) {
        let content = column(24);
        content.add_css_class("page");
        let view = self.view.borrow().clone();
        let dialog = self.dialog_view();
        if !dialog {
            self.modal.set_visible(false);
            self.modal_body.set_child(gtk::Widget::NONE);
            self.frame.set_sensitive(true);
            self.frame.remove_css_class("dimmed");
            self.playlist_play.set(None);
            self.song_rows.borrow_mut().clear();
            self.song_ids.borrow_mut().clear();
            self.selection_bar.take();
        }
        match view {
            View::Welcome(step) => self.welcome(&content, step),
            View::Award { hours, value } => self.award_page(&content, hours, value),
            View::Account => self.account_page(&content),
            View::Jam => self.jam_page(&content),
            View::Friends | View::Profile if !self.demo => self.social_page(&content, &view),
            View::ShareTrack(_) | View::ShareList(_) => self.social_page(&content, &view),
            View::Home if !self.demo => self.local_home(&content),
            View::Home => self.home(&content),
            View::Library => self.library(&content, false),
            View::Downloads => self.library(&content, true),
            View::Playlist(index) => self.playlist(&content, index),
            View::Search(query) => {
                content.append(&text(&format!("“{query}”"), "section-title"));
                if self.connected() {
                    self.remote_results(&content, &query);
                }
                if !self.connected() || self.online.show_library(&query) {
                    let mut results = self.catalog.borrow().matches(&query);
                    if self.connected() && self.has_search(&query) {
                        let c = self.catalog.borrow();
                        results.retain(|id| ranking::local_song(&c.media[*id]));
                    }
                    content.append(&label(
                        &format!("Resultados en la biblioteca · {}", results.len()),
                        "secondary",
                    ));
                    self.discovery_links(&content, &query);
                    self.songs(&content, results);
                }
            }
            View::Artist(artist) => self.artist(&content, &artist),
            View::Album(artist, album) => self.album(&content, (artist, album)),
            View::MusicAlbum { artist, title, id } => self.music_album(&content, artist, title, id),
            View::EditList(id, tracks) => self.edit_list(&content, id, tracks),
            View::AddSongs(id) => self.add_songs(&content, id),
            View::Stats if self.connected() => self.stats_page(&content),
            View::History => self.history_page(&content),
            View::Stats => {
                content.append(&heading("Tu actividad", 1));
                if self.demo {
                    self.metrics(&content);
                }
                content.append(&heading("Tus más escuchados", 2));
                let mut ids = self.catalog.borrow().songs(&Browser {
                    sort: Sort::Plays,
                    ..Default::default()
                });
                ids.truncate(12);
                self.songs(&content, ids);
            }
            View::Friends => {
                content.append(&heading("Amigos", 1));
                content.append(&label(
                    "Vista previa sin conexión · Jam y envío de canciones pendientes",
                    "secondary",
                ));
                for (i, friend) in ["Luna Díaz", "Mara Sol", "Nico Vera"].iter().enumerate() {
                    let line = row(12);
                    line.append(&self.cover(22 + i, 44));
                    line.append(&label(friend, "track-title"));
                    content.append(&line);
                }
            }
            View::Profile => {
                content.append(&self.cover(21, 100));
                content.append(&heading("Alex Ríos", 1));
                content.append(&label("@alex · Perfil de muestra", "secondary"));
                self.tiles(&content, false);
            }
            View::Settings => self.settings(&content),
            View::Help => {
                content.set_spacing(3);
                content.add_css_class("shortcuts");
                content.append(&heading("Atajos de teclado", 2));
                for (key, action) in [
                    ("Espacio", "Reproducir o pausar"),
                    ("← / →", "Anterior o siguiente"),
                    ("↑ / ↓", "Volumen ±5 %"),
                    ("M", "Silenciar o restaurar"),
                    ("Ctrl+K / /", "Buscar"),
                    ("Ctrl+A", "Seleccionar las canciones visibles"),
                    ("Alt+←", "Volver"),
                    ("Esc", "Cerrar o volver"),
                    ("?", "Atajos de teclado"),
                ] {
                    let line = row(16);
                    line.add_css_class("shortcut-row");
                    let key = label(key, "keycap");
                    key.set_xalign(0.5);
                    line.append(&key);
                    let desc = text(action, "secondary");
                    desc.set_xalign(1.);
                    line.append(&desc);
                    content.append(&line);
                }
            }
            View::Save(ids) => self.save_tracks(&content, ids),
        }
        if dialog {
            self.show_dialog(&content, reset);
            self.watch_people();
            return;
        }
        let scroll = self.main.vadjustment();
        let top = if reset { 0.0 } else { scroll.value() };
        self.main.set_child(Some(&content));
        self.watch_people();
        self.main.vadjustment().set_value(top);
        self.highlight();
    }

    fn settings(self: &Rc<Self>, content: &gtk::Box) {
        content.set_spacing(10);
        content.add_css_class("preferences");
        let inset = ((self.layout.get().center - 968) / 2).max(0);
        content.set_margin_start(inset);
        content.set_margin_end(inset);
        content.append(&heading("Ajustes", 1));
        if self.demo {
            content.append(&label(
                "Perfil de muestra · Reproducción simulada",
                "secondary",
            ));
        } else {
            content.append(&heading("Cuenta", 2));
            if self.connected() {
                let info = row(14);
                info.add_css_class("profile-strip");
                info.append(&self.avatar(52));
                let lines = column(4);
                lines.set_valign(Align::Center);
                lines.append(&text(&self.display_name(), "track-title"));
                let handle = self
                    .social
                    .profile
                    .borrow()
                    .as_ref()
                    .map(|p| p.handle())
                    .unwrap_or_default();
                lines.append(&text(&handle, "secondary"));
                info.append(&lines);
                let profile = community::button("Editar", Icon::Pencil);
                profile.add_css_class("outline");
                self.link(&profile, View::Profile);
                info.append(&profile);
                content.append(&info);
            }
            let account = setting_link(
                "Cuenta y sincronización",
                if self.connected() {
                    "Biblioteca, playlists y sesión"
                } else {
                    "Conecta tu cuenta de Ritmiq"
                },
            );
            self.link(&account, View::Account);
            content.append(&account);
            if self.connected() {
                let jam = setting_link("Jam y TV", "Escucha en grupo o controla tu televisor");
                self.link(&jam, View::Jam);
                content.append(&jam);
                let profile = setting_link(
                    "Compartir actividad",
                    "Elige si tus amigos pueden ver lo que escuchas",
                );
                self.link(&profile, View::Profile);
                content.append(&profile);
            }
        }
        content.append(&heading("Apariencia", 2));
        let weak = Rc::downgrade(self);
        let themes = [Theme::Dark, Theme::Light, Theme::System];
        let mode = ui::segments(
            &[
                ("Oscuro", Icon::Moon),
                ("Claro", Icon::Sun),
                ("Sistema", Icon::Monitor),
            ],
            themes.iter().position(|t| *t == self.theme.get()).unwrap(),
            move |i| {
                if let Some(s) = weak.upgrade() {
                    s.theme.set(themes[i]);
                    theme::set(&s.root, themes[i]);
                    s.save_appearance();
                }
            },
        );
        let theme_row = setting_row("Tema", "Claro, oscuro o según el sistema");
        mode.add_css_class("theme-choice");
        theme_row.append(&mode);
        content.append(&theme_row);
        let line = row(16);
        let reduce = ui::switch("Reducir movimiento");
        reduce.set_active(self.reduced.get());
        let weak = Rc::downgrade(self);
        reduce.connect_active_notify(move |switch| {
            if let Some(s) = weak.upgrade() {
                s.reduced.set(switch.is_active());
                theme::reduce_motion(&s.root, switch.is_active());
                s.save_appearance();
            }
        });
        line.add_css_class("setting-row");
        line.append(&setting_info(
            "Reducir movimiento",
            "Desactiva las animaciones y transiciones",
        ));
        line.append(&reduce);
        content.append(&line);
        if !self.demo {
            self.audio_settings(content);
            self.listening_preferences(content);
            self.search_settings(content);
            if self.connected() {
                self.connection_settings(content);
                content.append(&heading("Biblioteca", 2));
                let review = setting_link(
                    "Revisar información musical",
                    "Compara títulos y artistas antes de aplicar cambios",
                );
                self.click(&review, |s| s.review_music());
                content.append(&review);
                let reports = setting_link(
                    "Revisión de audio",
                    "Administración de versiones propuestas y reportes",
                );
                self.click(&reports, |s| s.review_audio());
                content.append(&reports);
                let auto = setting_row(
                    "Actualizar desde la nube",
                    "Cada cinco minutos. Publicar tus cambios sigue requiriendo confirmación.",
                );
                let switch = ui::switch("Actualizar desde la nube");
                switch.set_active(self.option_value("auto-refresh").as_deref() != Some("off"));
                let weak = Rc::downgrade(self);
                switch.connect_active_notify(move |b| {
                    if let Some(s) = weak.upgrade() {
                        s.save_option("auto-refresh", if b.is_active() { "on" } else { "off" });
                    }
                });
                auto.append(&switch);
                content.append(&auto);
            }
            content.append(&heading("Almacenamiento", 2));
            let catalog = self.catalog.borrow();
            let bytes: u64 = catalog
                .downloaded
                .iter()
                .filter_map(|&id| {
                    catalog.media[id]
                        .path
                        .as_ref()?
                        .metadata()
                        .ok()
                        .map(|m| m.len())
                })
                .sum();
            let line = community::detail(
                Icon::Download,
                "Descargas disponibles",
                &format!(
                    "{} canciones · {:.1} MiB",
                    catalog.downloaded.len(),
                    bytes as f64 / 1048576.
                ),
            );
            if self.connected() {
                let manage = community::button("Gestionar", Icon::ChevronRight);
                self.link(&manage, View::Downloads);
                line.append(&manage);
            }
            content.append(&line);
            self.artwork_settings(content);
        }
        content.append(&heading("Ayuda", 2));
        let guide = setting_link("Guía de Ritmiq", "Conoce el reproductor en seis pasos");
        self.link(&guide, View::Welcome(0));
        content.append(&guide);
        let help = ui::button(
            "Atajos de teclado",
            Some(Icon::Info),
            Variant::Subtle,
            Size::Medium,
        );
        self.link(&help, View::Help);
        help.set_halign(Align::Start);
        content.append(&help);
        content.append(&label(env!("CARGO_PKG_VERSION"), "mono"));
    }

    pub(super) fn quick_play(self: &Rc<Self>, line: &gtk::Box, index: usize, class: &str) {
        let b = ui::icon_button(Icon::Play, "Reproducir playlist");
        b.set_child(Some(&Icon::Play.filled(if class == "side-play" {
            12
        } else {
            14
        })));
        b.add_css_class(class);
        b.add_css_class("hover-play");
        b.set_halign(Align::End);
        b.set_valign(Align::Center);
        self.click(&b, move |s| {
            let tracks = s.catalog.borrow().tracks(index).to_vec();
            if !tracks.is_empty() {
                s.play(tracks, 0);
            }
        });
        if class == "side-play" {
            line.append(&b);
        } else if let Some(title) = line.last_child() {
            line.remove(&title);
            let wrap = gtk::Overlay::new();
            wrap.set_child(Some(&title));
            wrap.set_hexpand(true);
            wrap.set_overflow(gtk::Overflow::Visible);
            wrap.add_overlay(&b);
            line.append(&wrap);
        }
    }

    pub(super) fn tiles(self: &Rc<Self>, content: &gtk::Box, home: bool) {
        let columns = ((self.layout.get().center - 2 * INSET + 8) / 188).max(1);
        let grid = column(8);
        let mut line_of_tiles = row(8);
        let catalog = self.catalog.borrow();
        let keys = catalog.list_ids();
        let count = if home {
            1 + keys.len().min(5)
        } else {
            keys.len()
        };
        for i in 0..count {
            if i as i32 % columns == 0 {
                line_of_tiles = row(8);
                line_of_tiles.set_homogeneous(true);
                grid.append(&line_of_tiles);
            }
            let line = row(8);
            let (title, view) = if home && i == 0 {
                let art = Icon::Library.image(22);
                art.set_size_request(44, 44);
                art.set_valign(Align::Center);
                art.add_css_class("library-art");
                line.append(&art);
                ("Tu biblioteca", View::Library)
            } else {
                let index = keys[i - usize::from(home)];
                let art = self.list_art(index, 44);
                if index == FAVORITES {
                    art.add_css_class("quick-favorite");
                }
                line.append(&art);
                (catalog.lists[&index].title.as_str(), View::Playlist(index))
            };
            line.append(&text(title, "nav-label"));
            if let View::Playlist(index) = &view
                && !catalog.tracks(*index).is_empty()
            {
                self.quick_play(&line, *index, "tile-play");
            }
            let button = gtk::Button::builder()
                .child(&line)
                .css_classes(["quick"])
                .build();
            name(&button, title);
            self.link(&button, view);
            line_of_tiles.append(&button);
        }
        // CSS grid uses auto-fill: retain the unused columns on wide monitors.
        for _ in 0..(columns - count as i32 % columns) % columns {
            line_of_tiles.append(&row(0));
        }
        content.append(&grid);
    }

    fn metrics(self: &Rc<Self>, content: &gtk::Box) {
        let month = Metric::Month { minutes: 383 }.button();
        let streak = Metric::Streak {
            days: 17,
            fulfilled: true,
        }
        .button();
        self.link(&month, View::Stats);
        self.link(&streak, View::Stats);
        content.append(&activity::pair(&month, &streak));
    }

    pub(super) fn greeting(&self, content: &gtk::Box) {
        content.set_spacing(32);
        let header = column(4);
        let hour = if self.demo {
            12
        } else {
            glib::DateTime::now_local().map_or(12, |d| d.hour())
        };
        let greeting = match hour {
            6..=11 => "Buenos días",
            12..=19 => "Buenas tardes",
            _ => "Buenas noches",
        };
        let user = self.display_name();
        let caption = if user.is_empty() {
            greeting.to_owned()
        } else {
            format!("{greeting}, {user}")
        };
        let title = text(&caption, "title");
        title.add_css_class("greeting");
        if self.layout.get().center < 600 {
            title.add_css_class("small");
        }
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        header.append(&title);
        header.append(&label("¿Qué quieres escuchar hoy?", "subtitle"));
        content.append(&header);
    }

    fn home(self: &Rc<Self>, content: &gtk::Box) {
        self.greeting(content);
        self.tiles(content, true);
        self.metrics(content);
        self.shelf(
            content,
            "Continúa escuchando",
            "Retoma donde lo dejaste",
            vec![1, 5, 9, 13, 17, 21, 25],
        );
        self.shelf(
            content,
            "Tus más escuchados",
            "Últimos 30 días",
            (0..16).collect(),
        );
        self.shelf(
            content,
            "Porque escuchaste Mapa nocturno",
            "Canciones similares a Atlas Sur",
            (0..12).collect(),
        );
    }

    pub(super) fn shelf(
        self: &Rc<Self>,
        content: &gtk::Box,
        title: &str,
        subtitle: &str,
        ids: Vec<usize>,
    ) {
        if ids.is_empty() {
            return;
        }
        let shelf = column(16);
        shelf.set_margin_bottom(8);
        let header = row(12);
        header.add_css_class("shelf-head");
        if self.dimensions.get().0 >= 1100 && self.layout.get().center >= 600 {
            header.add_css_class("wide");
        }
        let labels = column(2);
        labels.set_hexpand(true);
        labels.append(&text(title, "shelf-title"));
        labels.append(&text(subtitle, "secondary"));
        header.append(&labels);
        let play = row(6);
        play.append(&Icon::Play.filled(14));
        play.append(&label("Reproducir", "caption"));
        let all = gtk::Button::builder()
            .css_classes(["action", "primary", "pill", "play-all"])
            .child(&play)
            .build();
        name(&all, &format!("Reproducir {title}"));
        all.set_valign(Align::End);
        let tracks = ids.clone();
        self.click(&all, move |s| s.play(tracks.clone(), 0));
        header.append(&all);
        shelf.append(&header);
        let cards = row(12);
        cards.set_halign(Align::Start);
        let width = if self.dimensions.get().0 < 1100 {
            150
        } else {
            180
        };
        for (i, &id) in ids.iter().enumerate() {
            let catalog = self.catalog.borrow();
            let t = &catalog.media[id];
            let card = column(4);
            let visual = gtk::Overlay::new();
            let side = width - 18;
            visual.set_size_request(side, side);
            if let Some(art) = t.art {
                visual.set_child(Some(&self.cover(art, side)));
            } else {
                let initials = t
                    .title
                    .split_whitespace()
                    .take(2)
                    .filter_map(|s| s.chars().next())
                    .collect::<String>()
                    .to_uppercase();
                let fallback = label(&initials, "fallback");
                fallback.set_size_request(side, side);
                if self.demo {
                    fallback.set_yalign(0.0);
                } else {
                    fallback.set_xalign(0.5);
                    fallback.add_css_class("monogram");
                    fallback.add_css_class(&format!("tint-{}", id % 5));
                }
                visual.set_child(Some(&fallback));
                if catalog.cloud.tracks.contains_key(&id) {
                    let cover = self.cloud_cover(id, side);
                    cover.add_css_class("shelf-cover");
                    cover.connect_paintable_notify(|img| {
                        if img.paintable().is_some_and(|p| p.is::<gdk::Texture>()) {
                            img.add_css_class("loaded");
                        }
                    });
                    visual.add_overlay(&cover);
                }
            }
            let play = Icon::Play.filled(18);
            play.add_css_class("card-play");
            play.set_halign(Align::End);
            play.set_valign(Align::End);
            play.set_can_target(false);
            visual.add_overlay(&play);
            card.append(&visual);
            card.append(&text(&t.title, "card-title"));
            card.append(&text(&t.artist, "card-artist"));
            let button = gtk::Button::builder()
                .child(&card)
                .css_classes(["music-card"])
                .hexpand(false)
                .width_request(width)
                .build();
            name(&button, &format!("Reproducir {}", t.title));
            let tracks = ids.clone();
            self.click(&button, move |s| s.play(tracks.clone(), i));
            cards.append(&button);
        }
        let scroller = gtk::ScrolledWindow::builder()
            .child(&cards)
            .vscrollbar_policy(PolicyType::Never)
            .hscrollbar_policy(PolicyType::Automatic)
            .height_request(width + 51)
            .build();
        if ids.len() as i32 * (width + 12) - 12 > self.layout.get().center - 2 * INSET {
            scroller.add_css_class("overflowing");
        }
        shelf.append(&scroller);
        content.append(&shelf);
    }

    fn playlist(self: &Rc<Self>, page: &gtk::Box, index: usize) {
        let catalog = self.catalog.borrow();
        let list = &catalog.lists[&index];
        let tracks = &list.tracks;
        let count = tracks.len();
        let hero = row(24);
        hero.set_margin_top(8);
        hero.set_margin_bottom(24);
        let w = self.layout.get().center;
        if index == 1 && self.demo {
            page.add_css_class("night");
        }
        let size = if w < 600 { 112 } else { 232 };
        let art = self.list_art(index, size);
        if self.connected() {
            page.add_css_class(if index == FAVORITES {
                "shade-rose"
            } else {
                "shade-purple"
            });
            if let Some(image) = art.downcast_ref::<gtk::Image>() {
                image.connect_paintable_notify(glib::clone!(
                    #[weak]
                    page,
                    move |img| {
                        if let Some(t) = img.paintable().and_downcast::<gdk::Texture>() {
                            page.remove_css_class("shade-purple");
                            page.add_css_class(art::tint(&t));
                        }
                    }
                ));
            }
        }
        art.add_css_class("playlist-art");
        art.set_valign(Align::End);
        if index == FAVORITES {
            hero.append(&art);
        } else {
            let edit = gtk::Button::builder()
                .child(&art)
                .valign(Align::End)
                .build();
            name(&edit, "Cambiar portada");
            self.link(&edit, View::EditList(Some(index), vec![]));
            hero.append(&edit);
        }
        let details = column(8);
        details.set_valign(Align::End);
        details.set_margin_bottom(12);
        details.append(&label("PLAYLIST", "eyebrow"));
        let title = label(&list.title, "playlist-title");
        title.set_wrap(true);
        title.set_wrap_mode(pango::WrapMode::WordChar);
        title.set_hexpand(true);
        title.set_lines(2);
        title.set_ellipsize(pango::EllipsizeMode::End);
        title.set_max_width_chars(1);
        let attrs = pango::AttrList::new();
        let pixels = if w < 600 {
            32
        } else {
            (self.dimensions.get().0 * 6 / 100).clamp(48, 96)
        };
        attrs.insert(pango::AttrInt::new_line_height_absolute(
            pixels * pango::SCALE,
        ));
        attrs.insert(pango::AttrSize::new_size_absolute(pixels * pango::SCALE));
        title.set_attributes(Some(&attrs));
        if w < 600 {
            title.add_css_class("small");
        } else if self.dimensions.get().0 < 1150 {
            title.add_css_class("medium");
        }
        details.append(&title);
        let minutes = tracks
            .iter()
            .map(|&id| catalog.media[id].seconds)
            .sum::<u64>()
            / 60;
        details.append(&label(
            &format!(
                "{count} canciones · {} h {} min",
                minutes / 60,
                minutes % 60
            ),
            "secondary",
        ));
        let saved = tracks
            .iter()
            .filter(|id| catalog.downloaded.contains(id))
            .count();
        let badge = label(&format!("↓  {saved}/{count} descargadas"), "offline-badge");
        badge.set_halign(Align::Start);
        if self.demo || self.connected() {
            details.append(&badge);
        }
        hero.append(&details);
        page.append(&hero);
        drop(catalog);
        self.playlist_actions(page, index);
    }

    pub(super) fn toggle_member(self: &Rc<Self>, index: usize, id: usize) {
        self.catalog.borrow_mut().toggle(index, &[id]);
        self.persist();
        if *self.view.borrow() == View::Playlist(index) {
            self.page(false);
        }
        self.update_transport();
    }

    pub(super) fn track(&self, id: usize, size: i32) -> gtk::Box {
        let catalog = self.catalog.borrow();
        let track = &catalog.media[id];
        let item = row(12);
        if let Some(art) = track.art {
            item.append(&self.cover(art, size));
        } else if catalog.cloud.tracks.contains_key(&id) {
            item.append(&self.cloud_cover(id, size));
        } else {
            item.append(&self.embedded_cover(id, size));
        }
        let meta = column(2);
        meta.set_valign(Align::Center);
        meta.append(&text(&track.title, "track-title"));
        meta.append(&text(&track.artist, "secondary"));
        item.append(&meta);
        item
    }

    fn visible_playback(&self) -> (Option<usize>, bool) {
        if let Some(tv) = self.tv_display() {
            let index = tv
                .track
                .and_then(|t| self.catalog.borrow().by_video(&t.yt_id));
            (index, tv.playing)
        } else {
            let p = self.player.borrow();
            (p.current(), p.playing)
        }
    }
    pub(super) fn highlight(&self) {
        let current = self.visible_playback().0;
        for (id, line) in self.song_rows.borrow().iter() {
            if Some(*id) == current {
                line.add_css_class("current")
            } else {
                line.remove_css_class("current")
            }
        }
        self.sync_playlist_play();
    }

    pub(super) fn sync_playlist_play(&self) {
        let Some(play) = self.playlist_play.upgrade() else {
            return;
        };
        let (current, playing) = self.visible_playback();
        let live = playing && current.is_some_and(|id| self.song_ids.borrow().contains(&id));
        if live != play.has_css_class("pulsing") {
            if live {
                play.add_css_class("pulsing");
                play.set_child(Some(&pulse_bars()));
            } else {
                play.remove_css_class("pulsing");
                play.set_child(Some(&Icon::Play.filled(26)));
            }
        }
        name(
            &play,
            if live {
                "Pausar playlist"
            } else {
                "Reproducir playlist"
            },
        );
        for (_, line) in self.song_rows.borrow().iter() {
            if live && line.has_css_class("current") {
                line.add_css_class("sounding");
            } else {
                line.remove_css_class("sounding");
            }
        }
    }
}

pub(super) fn setting_info(title: &str, caption: &str) -> gtk::Box {
    let group = column(4);
    group.set_hexpand(true);
    group.append(&text(title, "setting-name"));
    let subtitle = text(caption, "setting-sub");
    subtitle.set_tooltip_text(Some(caption));
    group.append(&subtitle);
    group
}
pub(super) fn setting_row(title: &str, caption: &str) -> gtk::Box {
    let line = row(12);
    line.add_css_class("setting-row");
    line.append(&setting_info(title, caption));
    line
}
fn setting_link(title: &str, caption: &str) -> gtk::Button {
    let line = setting_row(title, caption);
    line.append(&Icon::ChevronRight.image(16));
    let b = gtk::Button::builder()
        .child(&line)
        .css_classes(["setting-link"])
        .build();
    name(&b, title);
    b
}

pub(super) fn pulse_bars() -> gtk::Box {
    let bars = row(3);
    bars.set_halign(Align::Center);
    bars.set_valign(Align::Center);
    bars.add_css_class("pulses");
    bars.set_accessible_role(gtk::AccessibleRole::Presentation);
    for (i, h) in [11, 19, 14, 22].into_iter().enumerate() {
        let bar = column(0);
        bar.set_valign(Align::Center);
        bar.set_size_request(3, h);
        bar.add_css_class(&format!("pulse-{i}"));
        bars.append(&bar);
    }
    bars
}
