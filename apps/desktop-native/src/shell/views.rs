use super::*;
use ui::{Size, Variant};

impl Shell {
    pub(super) fn page(self: &Rc<Self>, reset: bool) {
        let content = column(24);
        content.add_css_class("page");
        let view = self.view.borrow().clone();
        self.song_rows.borrow_mut().clear();
        self.song_ids.borrow_mut().clear();
        self.selection_bar.take();
        match view {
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
                let results = self.catalog.borrow().matches(&query);
                content.append(&label(
                    &format!("Resultados en la biblioteca · {}", results.len()),
                    "secondary",
                ));
                self.discovery_links(&content, &query);
                self.songs(&content, results);
            }
            View::Artist(artist) => self.artist(&content, &artist),
            View::Album(artist, album) => self.album(&content, (artist, album)),
            View::EditList(id, tracks) => self.edit_list(&content, id, tracks),
            View::AddSongs(id) => self.add_songs(&content, id),
            View::Stats if self.connected() => self.stats_page(&content),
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
                    let key = label(key, "mono");
                    key.set_width_chars(14);
                    line.append(&key);
                    line.append(&label(action, "secondary"));
                    content.append(&line);
                }
            }
            View::Save(ids) => self.save_tracks(&content, ids),
        }
        let scroll = self.main.vadjustment();
        let top = if reset { 0.0 } else { scroll.value() };
        self.main.set_child(Some(&content));
        self.watch_people();
        self.main.vadjustment().set_value(top);
        self.highlight();
    }

    fn settings(self: &Rc<Self>, content: &gtk::Box) {
        content.append(&heading("Ajustes", 1));
        if self.demo {
            content.append(&label(
                "Perfil de muestra · Reproducción simulada",
                "secondary",
            ));
        } else {
            let account = ui::button(
                "Cuenta y sincronización",
                Some(Icon::User),
                Variant::Subtle,
                Size::Medium,
            );
            account.set_halign(Align::Start);
            self.link(&account, View::Account);
            content.append(&account);
            if self.connected() {
                let jam = ui::button("Jam y TV", Some(Icon::Cast), Variant::Subtle, Size::Medium);
                jam.set_halign(Align::Start);
                self.link(&jam, View::Jam);
                content.append(&jam);
                let profile = ui::button(
                    "Mi perfil y privacidad",
                    Some(Icon::UserCheck),
                    Variant::Subtle,
                    Size::Medium,
                );
                profile.set_halign(Align::Start);
                self.link(&profile, View::Profile);
                content.append(&profile);
            }
            self.audio_settings(content);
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
        mode.set_halign(Align::Start);
        content.append(&mode);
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
        line.append(&label("Reducir movimiento", "secondary"));
        line.append(&reduce);
        content.append(&line);
        if !self.demo {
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
        }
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
                line.append(&self.list_art(index, 44));
                (catalog.lists[&index].title.as_str(), View::Playlist(index))
            };
            line.append(&text(title, "nav-label"));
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

    fn home(self: &Rc<Self>, content: &gtk::Box) {
        content.set_spacing(32);
        let header = column(4);
        let title = text("Buenas tardes, Alex Ríos", "title");
        title.add_css_class("greeting");
        if self.layout.get().center < 600 {
            title.add_css_class("small");
        }
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        header.append(&title);
        header.append(&label("¿Qué quieres escuchar hoy?", "subtitle"));
        content.append(&header);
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

    fn shelf(self: &Rc<Self>, content: &gtk::Box, title: &str, subtitle: &str, ids: Vec<usize>) {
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
        let play = row(8);
        play.append(&Icon::Play.filled(14));
        play.append(&label("Reproducir", "caption"));
        let all = gtk::Button::builder()
            .css_classes(["action", "primary", "pill"])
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
            if let Some(art) = t.art {
                card.append(&self.cover(art, width - 18));
            } else {
                let fallback = label(if self.demo { "SG" } else { "♪" }, "fallback");
                fallback.set_size_request(width - 18, width - 18);
                fallback.set_yalign(0.0);
                card.append(&fallback);
            }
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
        if index == 1 {
            page.add_css_class("night");
        }
        let size = if w < 600 { 112 } else { 232 };
        let art = self.list_art(index, size);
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
            let fallback = Icon::Music.image(size / 2);
            fallback.set_size_request(size, size);
            fallback.set_valign(Align::Center);
            fallback.add_css_class("blank");
            item.append(&fallback);
        }
        let meta = column(2);
        meta.set_valign(Align::Center);
        meta.append(&text(&track.title, "track-title"));
        meta.append(&text(&track.artist, "secondary"));
        item.append(&meta);
        item
    }

    pub(super) fn highlight(&self) {
        let current = self.player.borrow().current();
        for (id, line) in self.song_rows.borrow().iter() {
            if Some(*id) == current {
                line.add_css_class("current")
            } else {
                line.remove_css_class("current")
            }
        }
    }
}
