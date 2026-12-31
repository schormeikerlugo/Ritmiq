use super::*;
use ui::{Size, Variant};

impl Shell {
    pub(super) fn page(self: &Rc<Self>, reset: bool) {
        let content = column(24);
        content.add_css_class("page");
        let view = self.view.borrow().clone();
        self.song_rows.borrow_mut().clear();
        match view {
            View::Home => self.home(&content),
            View::Library => {
                content.append(&heading("Tu biblioteca", 1));
                self.tiles(&content, false);
                content.append(&heading("Canciones", 2));
                self.songs(&content, (0..TRACKS.len()).collect());
            }
            View::Downloads => {
                content.append(&heading("Descargas", 1));
                content.append(&label("16 canciones de muestra · 64 MB", "secondary"));
                self.songs(
                    &content,
                    (0..TRACKS.len()).filter(|&id| TRACKS[id].saved).collect(),
                );
            }
            View::Playlist(index) => self.playlist(&content, index),
            View::Search(query) => {
                content.append(&text(&format!("“{query}”"), "section-title"));
                let results = model::matches(&query);
                content.append(&label(
                    &format!("Resultados en la biblioteca de muestra · {}", results.len()),
                    "secondary",
                ));
                self.songs(&content, results);
            }
            View::Artist(artist) => {
                content.append(&text(artist, "title"));
                content.append(&heading("Tus canciones", 2));
                self.songs(
                    &content,
                    (0..TRACKS.len())
                        .filter(|&id| TRACKS[id].artist == artist)
                        .collect(),
                );
            }
            View::Stats => {
                content.append(&heading("Tu actividad", 1));
                self.metrics(&content);
                content.append(&heading("Tus más escuchados", 2));
                self.songs(&content, (0..12).collect());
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
            View::Save(id) => {
                content.append(&heading("Guardar en playlist", 2));
                content.append(&text(TRACKS[id].title, "secondary"));
                let options = column(4);
                for (i, (title, _)) in LISTS.iter().enumerate() {
                    let added = self.lists.borrow()[i].contains(&id);
                    let button = ui::button(
                        title,
                        Some(if added { Icon::Check } else { Icon::Plus }),
                        Variant::Subtle,
                        Size::Medium,
                    );
                    self.click(&button, move |s| {
                        s.toggle_member(i, id);
                        s.back();
                    });
                    options.append(&button);
                }
                content.append(&options);
            }
        }
        let scroll = self.main.vadjustment();
        let top = if reset { 0.0 } else { scroll.value() };
        self.main.set_child(Some(&content));
        self.main.vadjustment().set_value(top);
        self.highlight();
    }

    fn settings(self: &Rc<Self>, content: &gtk::Box) {
        content.append(&heading("Ajustes", 1));
        content.append(&label(
            "Ritmiq Native · Vista previa local, sin audio ni sincronización",
            "secondary",
        ));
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
            }
        });
        line.append(&label("Reducir movimiento", "secondary"));
        line.append(&reduce);
        content.append(&line);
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

    fn tiles(self: &Rc<Self>, content: &gtk::Box, home: bool) {
        let columns = ((self.layout.get().center - 2 * INSET + 8) / 188).max(1);
        let grid = column(8);
        let mut line_of_tiles = row(8);
        let count = if home { 6 } else { LISTS.len() };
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
                let index = i - usize::from(home);
                line.append(&self.list_art(index, 44));
                (LISTS[index].0, View::Playlist(index))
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
            let t = &TRACKS[id];
            let card = column(4);
            if let Some(art) = t.art {
                card.append(&self.cover(art, width - 18));
            } else {
                let fallback = label("SG", "fallback");
                fallback.set_size_request(width - 18, width - 18);
                fallback.set_yalign(0.0);
                card.append(&fallback);
            }
            card.append(&text(t.title, "card-title"));
            card.append(&text(t.artist, "card-artist"));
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
        let tracks = self.lists.borrow()[index].clone();
        let count = tracks.len();
        let hero = row(24);
        hero.set_margin_top(8);
        hero.set_margin_bottom(20);
        let w = self.layout.get().center;
        if index == 1 {
            page.add_css_class("night");
        }
        let size = if w < 600 { 112 } else { 232 };
        hero.append(&self.list_art(index, size));
        let details = column(8);
        details.set_valign(Align::Center);
        details.append(&label("PLAYLIST", "eyebrow"));
        let title = label(LISTS[index].0, "playlist-title");
        title.set_wrap(true);
        title.set_wrap_mode(pango::WrapMode::WordChar);
        title.set_hexpand(true);
        title.set_lines(2);
        title.set_ellipsize(pango::EllipsizeMode::End);
        title.set_max_width_chars(1);
        if w < 600 {
            title.add_css_class("small");
        } else if self.dimensions.get().0 < 1150 {
            title.add_css_class("medium");
        }
        details.append(&title);
        let minutes = tracks.iter().map(|&id| TRACKS[id].seconds).sum::<u32>() / 60;
        details.append(&label(
            &format!(
                "{count} canciones · {} h {} min",
                minutes / 60,
                minutes % 60
            ),
            "secondary",
        ));
        let saved = tracks.iter().filter(|&&id| TRACKS[id].saved).count();
        details.append(&label(&format!("{saved}/{count} descargadas"), "eyebrow"));
        hero.append(&details);
        page.append(&hero);
        let actions = row(12);
        let play = ui::icon_button(Icon::Play, "Reproducir playlist");
        play.set_child(Some(&Icon::Play.filled(26)));
        play.add_css_class("big-play");
        play.set_sensitive(count > 0);
        let all = tracks.clone();
        self.click(&play, move |s| s.play(all.clone(), 0));
        actions.append(&play);
        let shuffle = ui::icon_button(Icon::Shuffle, "Reproducir aleatorio");
        shuffle.set_sensitive(count > 0);
        let all = tracks.clone();
        self.click(&shuffle, move |s| {
            s.player.borrow_mut().queue.shuffle = 1;
            s.play(all.clone(), glib::random_int() as usize % count);
        });
        actions.append(&shuffle);
        let filter = ui::search("Filtrar canciones…");
        filter.set_width_chars(8);
        filter.set_max_width_chars(26);
        let space = row(0);
        space.set_hexpand(true);
        actions.append(&space);
        actions.append(&filter);
        page.append(&actions);
        self.songs(page, tracks);
        let weak = Rc::downgrade(self);
        filter.connect_changed(move |entry| {
            if let Some(s) = weak.upgrade() {
                let hits = model::matches(&entry.text());
                for (id, line) in s.song_rows.borrow().iter() {
                    line.set_visible(hits.contains(id));
                }
            }
        });
    }

    pub(super) fn toggle_member(self: &Rc<Self>, index: usize, id: usize) {
        {
            let mut lists = self.lists.borrow_mut();
            let list = &mut lists[index];
            if list.contains(&id) {
                list.retain(|&t| t != id)
            } else {
                list.push(id);
            }
        }
        if *self.view.borrow() == View::Playlist(index) {
            self.page(false);
        }
        self.update_transport();
    }

    pub(super) fn track(&self, id: usize, size: i32) -> gtk::Box {
        let track = &TRACKS[id];
        let item = row(12);
        if let Some(art) = track.art {
            item.append(&self.cover(art, size));
        } else {
            let fallback = Icon::Music.image(size / 2);
            fallback.set_size_request(size, size);
            item.append(&fallback);
        }
        let meta = column(2);
        meta.set_valign(Align::Center);
        meta.append(&text(track.title, "track-title"));
        meta.append(&text(track.artist, "secondary"));
        item.append(&meta);
        item
    }

    fn songs(self: &Rc<Self>, page: &gtk::Box, ids: Vec<usize>) {
        if ids.is_empty() {
            page.append(&label("No hay canciones para mostrar.", "secondary"));
            return;
        }
        let list = column(0);
        let ids = Rc::new(ids);
        for (i, &id) in ids.iter().enumerate() {
            let line = row(12);
            line.add_css_class("song");
            let index = label(&(i + 1).to_string(), "mono");
            index.set_width_chars(3);
            line.append(&index);
            let play = gtk::Button::builder()
                .child(&self.track(id, 44))
                .hexpand(true)
                .build();
            name(&play, &format!("Reproducir {}", TRACKS[id].title));
            let songs = ids.clone();
            self.click(&play, move |s| s.play((*songs).clone(), i));
            line.append(&play);
            if TRACKS[id].saved {
                let saved = Icon::ArrowDownToLine.image(14);
                saved.add_css_class("saved");
                saved.set_tooltip_text(Some("Descargada"));
                line.append(&saved);
            }
            line.append(&label(&model::time(TRACKS[id].seconds as u64), "secondary"));
            let add = ui::icon_button(Icon::ListPlus, "Añadir a la cola");
            self.click(&add, move |s| {
                s.change_player(|p| p.append(id));
            });
            line.append(&add);
            let save = ui::icon_button(Icon::Plus, "Guardar en playlist");
            self.link(&save, View::Save(id));
            line.append(&save);
            self.song_rows.borrow_mut().push((id, line.clone()));
            list.append(&line);
        }
        page.append(&list);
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
