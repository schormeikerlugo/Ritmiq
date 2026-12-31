use super::*;
use ui::{Size, Variant};

impl Shell {
    pub(super) fn library(self: &Rc<Self>, page: &gtk::Box, downloads: bool) {
        page.set_spacing(0);
        page.add_css_class("library");
        if downloads {
            self.browser.borrow_mut().tab = Tab::Downloaded;
        }
        let header = row(12);
        let avatar = gtk::Button::builder()
            .label("A")
            .css_classes(["library-avatar"])
            .build();
        name(&avatar, "Cuenta");
        self.link(&avatar, View::Profile);
        if self.connected() {
            avatar.set_child(Some(&self.avatar(36)));
            header.append(&avatar);
        } else if self.demo {
            header.append(&avatar);
        }
        let title = heading(
            if downloads {
                "Descargas"
            } else {
                "Tu biblioteca"
            },
            if downloads { 1 } else { 2 },
        );
        title.set_hexpand(true);
        header.append(&title);
        let find = ui::icon_button(Icon::Search, "Buscar en biblioteca");
        let create = ui::icon_button(Icon::FolderPlus, "Nueva playlist");
        self.link(&create, View::EditList(None, vec![]));
        header.append(&find);
        header.append(&create);
        page.append(&header);
        if downloads {
            let subtitle = label(
                "Música guardada en este dispositivo para escuchar sin conexión.",
                "secondary",
            );
            subtitle.set_wrap(true);
            subtitle.set_margin_top(6);
            page.append(&subtitle);
        }

        let results = column(8);
        let query = ui::search("Buscar en biblioteca…");
        query.set_text(&self.browser.borrow().query);
        query.set_visible(self.browser.borrow().search_open);
        query.set_margin_top(12);
        self.click(
            &find,
            glib::clone!(
                #[weak]
                query,
                move |s| {
                    let open = !gtk::prelude::WidgetExt::is_visible(&query);
                    s.browser.borrow_mut().search_open = open;
                    query.set_visible(open);
                    if open {
                        query.grab_focus();
                    } else {
                        query.set_text("");
                    }
                }
            ),
        );
        let weak = Rc::downgrade(self);
        query.connect_changed(glib::clone!(
            #[weak]
            results,
            move |entry| {
                if let Some(s) = weak.upgrade() {
                    s.browser.borrow_mut().query = entry.text().to_string();
                    s.browser.borrow_mut().page = 0;
                    s.library_results(&results);
                }
            }
        ));
        page.append(&query);

        let tab = self.browser.borrow().tab;
        if !downloads {
            let chips = row(8);
            chips.add_css_class("filters");
            let narrow = self.layout.get().center < 540;
            for (filter, caption) in [
                (Tab::Playlists, "Playlists"),
                (Tab::Artists, "Artistas"),
                (Tab::Downloaded, "Descargados"),
                (Tab::Songs, "Canciones"),
            ] {
                if filter == Tab::Downloaded && !self.demo && !self.connected() {
                    continue;
                }
                let button = gtk::Button::builder()
                    .label(caption)
                    .css_classes(["chip"])
                    .build();
                if narrow {
                    button.add_css_class("dense");
                }
                if filter == tab {
                    button.add_css_class("chosen");
                }
                button.update_state(&[gtk::accessible::State::Pressed(if filter == tab {
                    gtk::AccessibleTristate::True
                } else {
                    gtk::AccessibleTristate::False
                })]);
                self.click(&button, move |s| {
                    let mut b = s.browser.borrow_mut();
                    b.tab = filter;
                    b.page = 0;
                    b.selected = None;
                    drop(b);
                    s.page(true);
                });
                chips.append(&button);
            }
            page.append(&chips);
        }
        let tools = row(12);
        tools.add_css_class("library-tools");
        let sort = gtk::DropDown::from_strings(&["Recientes", "A–Z", "Más reproducidos"]);
        sort.add_css_class("sort");
        sort.update_property(&[Property::Label("Ordenar por")]);
        let modes = [Sort::Recent, Sort::Name, Sort::Plays];
        sort.set_selected(
            modes
                .iter()
                .position(|&m| m == self.browser.borrow().sort)
                .unwrap() as u32,
        );
        let weak = Rc::downgrade(self);
        sort.connect_selected_notify(glib::clone!(
            #[weak]
            results,
            move |menu| {
                if let Some(s) = weak.upgrade()
                    && let Some(&mode) = modes.get(menu.selected() as usize)
                {
                    s.browser.borrow_mut().sort = mode;
                    s.browser.borrow_mut().page = 0;
                    s.library_results(&results);
                }
            }
        ));
        tools.append(&sort);
        let space = row(0);
        space.set_hexpand(true);
        tools.append(&space);
        if matches!(tab, Tab::Songs | Tab::Downloaded) {
            let active = self.browser.borrow().selected.is_some();
            let select = ui::button(
                if active { "Cancelar" } else { "Seleccionar" },
                Some(Icon::ListChecks),
                Variant::Subtle,
                Size::Small,
            );
            self.click(&select, move |s| s.selection_mode(!active));
            tools.append(&select);
        }
        page.append(&tools);
        self.library_results(&results);
        page.append(&results);
    }

    fn library_results(self: &Rc<Self>, results: &gtk::Box) {
        clear(results);
        self.song_rows.borrow_mut().clear();
        self.song_ids.borrow_mut().clear();
        self.selection_bar.take();
        let b = self.browser.borrow().clone();
        let c = self.catalog.borrow();
        let list = column(0);
        match b.tab {
            Tab::Playlists => {
                for id in c.playlists(&b) {
                    let item = &c.lists[&id];
                    let art = self.list_art(id, 56);
                    art.add_css_class("library-cover");
                    let caption = if id == FAVORITES {
                        "Playlist · Tus favoritas"
                    } else {
                        "Playlist"
                    };
                    self.library_line(&list, &item.title, caption, &art, View::Playlist(id));
                }
            }
            Tab::Artists => {
                let artists = c.artists(&b);
                if artists.len() > 80 {
                    let wrapper = scroll("artist-results");
                    wrapper.set_child(Some(&virtual_rows(self, artists, |s, &(id, plays)| {
                        let row = column(0);
                        s.artist_row(&row, id, plays);
                        row.upcast()
                    })));
                    results.append(&wrapper);
                    return;
                }
                for (id, plays) in artists {
                    self.artist_row(&list, id, plays);
                }
            }
            Tab::Songs | Tab::Downloaded => {
                if b.tab == Tab::Downloaded {
                    let stats = row(16);
                    stats.add_css_class("download-stats");
                    stats.set_homogeneous(true);
                    let count = c.downloaded.len();
                    let size = if self.demo {
                        format!("{} MB", count * 4)
                    } else {
                        let bytes: u64 = c
                            .downloaded
                            .iter()
                            .filter_map(|&id| {
                                c.media[id].path.as_ref()?.metadata().ok().map(|m| m.len())
                            })
                            .sum();
                        format!("{:.1} MB", bytes as f64 / 1048576.)
                    };
                    for (icon, value, unit) in [
                        (
                            Icon::ArrowDownToLine,
                            count.to_string(),
                            "canciones descargadas",
                        ),
                        (Icon::Disc3, size, "ocupados en disco"),
                    ] {
                        let stat = row(12);
                        stat.set_valign(Align::Center);
                        let badge = icon.image(16);
                        badge.add_css_class("stat-icon");
                        stat.append(&badge);
                        let meta = column(0);
                        meta.append(&label(&value, "stat-value"));
                        meta.append(&text(unit, "card-artist"));
                        stat.append(&meta);
                        stats.append(&stat);
                    }
                    results.append(&stats);
                }
                self.songs(results, c.songs(&b));
                return;
            }
        }
        if list.first_child().is_none() {
            list.append(&label("No se encontraron resultados.", "secondary"));
        }
        results.append(&list);
    }

    fn artist_row(self: &Rc<Self>, list: &gtk::Box, id: usize, plays: usize) {
        let c = self.catalog.borrow();
        let artist = &c.media[id].artist;
        let art = if c.cloud.tracks.contains_key(&id) {
            self.cloud_cover(id, 56)
        } else {
            self.cover(c.media[id].art.unwrap_or(id), 56)
        };
        art.add_css_class("avatar");
        self.library_line(
            list,
            artist,
            &format!("Artista · {plays} reproducciones"),
            &art,
            View::Artist(artist.clone()),
        );
    }

    fn library_line(
        self: &Rc<Self>,
        parent: &gtk::Box,
        title: &str,
        subtitle: &str,
        art: &impl IsA<gtk::Widget>,
        view: View,
    ) {
        let line = row(12);
        line.append(art);
        let meta = column(5);
        meta.set_valign(Align::Center);
        meta.append(&text(title, "entry-title"));
        meta.append(&text(subtitle, "entry-subtitle"));
        line.append(&meta);
        let button = gtk::Button::builder()
            .child(&line)
            .css_classes(["library-line"])
            .build();
        name(&button, title);
        if let View::Playlist(id) = view
            && self.browser.borrow().sort == Sort::Recent
            && self.browser.borrow().query.is_empty()
        {
            self.attach_list_drag(&button, id);
        }
        self.link(&button, view);
        parent.append(&button);
    }

    pub(super) fn songs(self: &Rc<Self>, page: &gtk::Box, ids: Vec<usize>) {
        const PAGE: usize = 80;
        self.song_rows.borrow_mut().clear();
        self.selection_bar.take();
        let selecting = self.browser.borrow().selected.is_some();
        if selecting {
            let bar = row(4);
            bar.add_css_class("selection-bar");
            bar.set_accessible_role(gtk::AccessibleRole::Toolbar);
            bar.update_property(&[Property::Label("Acciones de selección")]);
            page.append(&bar);
            self.selection_bar.replace(Some(bar));
            if let Some(selected) = self.browser.borrow_mut().selected.as_mut() {
                let visible: std::collections::HashSet<_> = ids.iter().copied().collect();
                selected.retain(|id| visible.contains(id));
            }
        }
        let view = self.view.borrow().clone();
        let library = matches!(view, View::Library | View::Downloads);
        let album = matches!(view, View::Album(..));
        let artist = matches!(view, View::Artist(_));
        let playlist = if let View::Playlist(id) = view {
            Some(id)
        } else {
            None
        };
        let list = column(if selecting {
            4
        } else if artist {
            2
        } else if album {
            1
        } else {
            0
        });
        if ids.is_empty() {
            let message = if self.browser.borrow().query.is_empty() {
                "No hay canciones para mostrar."
            } else {
                "No hay canciones que coincidan."
            };
            list.append(&label(message, "secondary"));
        }
        // Keep the entire filtered order for playback, without constructing
        // thousands of GTK menus, labels and drag controllers at startup.
        let pages = ids.len().div_ceil(PAGE);
        let current = self.browser.borrow().page.min(pages.saturating_sub(1));
        self.browser.borrow_mut().page = current;
        if pages > 1 {
            let pager = row(8);
            pager.append(&text(
                &format!(
                    "Página {} de {} · {} canciones",
                    current + 1,
                    pages,
                    ids.len()
                ),
                "secondary",
            ));
            for (prev, icon, title) in [
                (true, Icon::ChevronLeft, "Página anterior"),
                (false, Icon::ChevronRight, "Página siguiente"),
            ] {
                let button = ui::icon_button(icon, title);
                button.set_sensitive(if prev {
                    current > 0
                } else {
                    current + 1 < pages
                });
                self.click(&button, move |s| {
                    s.browser.borrow_mut().page = if prev {
                        current.saturating_sub(1)
                    } else {
                        current + 1
                    };
                    s.page(true);
                });
                pager.append(&button);
            }
            page.append(&pager);
        }
        let catalog = self.catalog.borrow();
        for (i, &id) in ids.iter().enumerate().skip(current * PAGE).take(PAGE) {
            let t = &catalog.media[id];
            let line = row(8);
            line.add_css_class("song");
            if library {
                line.add_css_class("library-song");
            }
            if album {
                line.add_css_class("album-song");
            }
            if artist {
                line.add_css_class("artist-song");
            }
            let content = row(12);
            if !library && !selecting {
                let number = label(&(i + 1).to_string(), "song-number");
                number.set_xalign(0.5);
                number.set_width_chars(3);
                let slot = gtk::Overlay::new();
                slot.set_size_request(26, 22);
                slot.set_child(Some(&number));
                let bars = views::pulse_bars();
                slot.add_overlay(&bars);
                let hover = Icon::Play.filled(14);
                hover.add_css_class("hover-icon");
                slot.add_overlay(&hover);
                content.append(&slot);
            }
            if !album {
                let size = if library { 56 } else { 44 };
                if let Some(art) = t.art {
                    let image = self.cover(art, size);
                    if library {
                        image.add_css_class("library-cover");
                    }
                    content.append(&image);
                } else if catalog.cloud.tracks.contains_key(&id) {
                    content.append(&self.cloud_cover(id, size));
                } else {
                    let blank = Icon::Music.image(20);
                    blank.set_size_request(size, size);
                    blank.add_css_class("blank");
                    blank.set_valign(Align::Center);
                    content.append(&blank);
                }
            }
            let meta = column(if library { 5 } else { 2 });
            meta.set_valign(Align::Center);
            meta.append(&text(
                &t.title,
                if library {
                    "entry-title"
                } else {
                    "track-title"
                },
            ));
            if !album && !artist {
                let subtitle =
                    if self.demo && library && self.browser.borrow().tab == Tab::Downloaded {
                        format!("{} · 4.00 MB", t.artist)
                    } else {
                        t.artist.to_owned()
                    };
                meta.append(&text(
                    &subtitle,
                    if library {
                        "entry-subtitle"
                    } else {
                        "secondary"
                    },
                ));
            }
            content.append(&meta);
            if selecting {
                let check = gtk::CheckButton::builder()
                    .child(&content)
                    .hexpand(true)
                    .build();
                check.update_property(&[Property::Label(&format!("Seleccionar {}", t.title))]);
                let active = self
                    .browser
                    .borrow()
                    .selected
                    .as_ref()
                    .is_some_and(|set| set.contains(&id));
                check.set_active(active);
                if active {
                    line.add_css_class("marked");
                }
                let weak = Rc::downgrade(self);
                check.connect_toggled(glib::clone!(
                    #[weak]
                    line,
                    move |button| {
                        if let Some(s) = weak.upgrade()
                            && !s.updating.get()
                        {
                            if let Some(selected) = s.browser.borrow_mut().selected.as_mut() {
                                if button.is_active() {
                                    selected.insert(id);
                                    line.add_css_class("marked");
                                } else {
                                    selected.remove(&id);
                                    line.remove_css_class("marked");
                                }
                            }
                            s.sync_selection();
                        }
                    }
                ));
                line.append(&check);
            } else {
                let play = gtk::Button::builder().child(&content).hexpand(true).build();
                name(&play, &format!("Reproducir {}", t.title));
                self.click(&play, move |s| s.play(s.visible_songs(), i));
                line.append(&play);
            }
            if self.catalog.borrow().downloaded.contains(&id) && !library && !album && !artist {
                let badge = Icon::CheckCircle2.filled(14);
                badge.add_css_class("saved");
                badge.set_tooltip_text(Some("Descargada"));
                line.append(&badge);
            }
            if !selecting {
                if playlist.is_none() && !library {
                    line.append(&label(&model::time(t.seconds), "entry-subtitle"));
                }
                line.append(&self.song_menu(id, playlist));
                if let Some(index) = playlist
                    && self.browser.borrow().query.is_empty()
                {
                    self.attach_reorder(&line, index, id);
                }
            }
            self.song_rows.borrow_mut().push((id, line.clone()));
            list.append(&line);
        }
        page.append(&list);
        self.song_ids.replace(ids);
        self.sync_selection();
        self.highlight();
    }

    pub(super) fn visible_songs(&self) -> Vec<usize> {
        self.song_ids.borrow().clone()
    }

    pub(super) fn selection_mode(self: &Rc<Self>, enabled: bool) {
        self.browser.borrow_mut().selected = enabled.then(Default::default);
        self.page(false);
    }

    pub(super) fn select_all(self: &Rc<Self>) {
        self.browser.borrow_mut().select_all(&self.visible_songs());
        self.updating.set(true);
        for (id, line) in self.song_rows.borrow().iter() {
            let active = self
                .browser
                .borrow()
                .selected
                .as_ref()
                .is_some_and(|s| s.contains(id));
            if let Some(check) = line.first_child().and_downcast::<gtk::CheckButton>() {
                check.set_active(active);
            }
            if active {
                line.add_css_class("marked");
            } else {
                line.remove_css_class("marked");
            }
        }
        self.updating.set(false);
        self.sync_selection();
    }

    fn sync_selection(self: &Rc<Self>) {
        let slot = self.selection_bar.borrow();
        let Some(bar) = slot.as_ref() else { return };
        clear(bar);
        let visible = self.visible_songs();
        let ids = self.browser.borrow().selection(&visible);
        let n = ids.len();
        let all = n > 0 && n == visible.len();
        let mark = ui::icon_button(
            if all {
                Icon::CheckSquare
            } else {
                Icon::ListChecks
            },
            if all {
                "Deseleccionar todo"
            } else {
                "Seleccionar todo"
            },
        );
        mark.set_sensitive(!visible.is_empty());
        self.click(&mark, |s| s.select_all());
        bar.append(&mark);
        let short = self.layout.get().center < 600;
        bar.append(&text(
            &if short {
                format!("{n}/{}", visible.len())
            } else if n == 1 {
                "1 seleccionada".into()
            } else {
                format!("{n} seleccionadas")
            },
            "selection-count",
        ));
        let cat = self.catalog.borrow();
        let downloaded = n > 0 && ids.iter().all(|i| cat.downloaded.contains(i));
        let liked = n > 0 && ids.iter().all(|&id| cat.liked(id));
        let playlist = if let View::Playlist(i) = *self.view.borrow() {
            Some(i)
        } else {
            None
        };
        for (icon, title) in [
            (Icon::PlayCircle, "Reproducir selección"),
            (Icon::ListPlus, "Añadir a la cola"),
            (
                Icon::Heart,
                if liked {
                    "Quitar de favoritas"
                } else {
                    "Añadir a favoritas"
                },
            ),
            (Icon::Plus, "Añadir a otra playlist"),
            (
                Icon::Download,
                if !self.demo {
                    if downloaded {
                        "Gestionar descargas"
                    } else {
                        "Descargar selección"
                    }
                } else if downloaded {
                    "Quitar descargas de muestra"
                } else {
                    "Descargar selección de muestra"
                },
            ),
            (
                Icon::Trash2,
                if playlist.is_some() {
                    "Quitar de esta playlist"
                } else {
                    "Eliminar de la biblioteca"
                },
            ),
            (Icon::X, "Cancelar selección"),
        ] {
            if !self.demo && !self.connected() && icon == Icon::Download {
                continue;
            }
            let b = ui::icon_button(icon, title);
            if icon == Icon::Heart && liked {
                b.set_child(Some(&Icon::Heart.filled(18)));
            }
            b.set_sensitive(n > 0 || icon == Icon::X);
            let ids = ids.clone();
            self.click(&b, move |s| match icon {
                Icon::PlayCircle => {
                    s.play(ids.clone(), 0);
                    s.selection_mode(false);
                }
                Icon::ListPlus => {
                    s.enqueue(&ids);
                    s.selection_mode(false);
                }
                Icon::Plus => s.navigate(View::Save(ids.clone())),
                Icon::Heart => {
                    s.catalog.borrow_mut().toggle(FAVORITES, &ids);
                    s.persist();
                    s.selection_mode(false);
                    s.update_transport();
                }
                Icon::Download => s.change_downloads(&ids),
                Icon::Trash2 => s.confirm_removal(playlist, ids.clone()),
                _ => s.selection_mode(false),
            });
            bar.append(&b);
        }
    }
}
