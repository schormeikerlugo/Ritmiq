use super::*;
use ui::{Size, Variant};

fn menu(title: &str) -> gtk::MenuButton {
    let b = gtk::MenuButton::builder()
        .child(&Icon::MoreHorizontal.image(20))
        .valign(Align::Center)
        .css_classes(["actions-menu"])
        .tooltip_text(title)
        .build();
    b.update_property(&[Property::Label(title)]);
    b
}

impl Shell {
    pub(super) fn playlist_actions(self: &Rc<Self>, page: &gtk::Box, index: usize) {
        page.set_spacing(20);
        let tracks = self.catalog.borrow().tracks(index).to_vec();
        let actions = row(8);
        let play = ui::icon_button(Icon::Play, "Reproducir playlist");
        play.set_child(Some(&Icon::Play.filled(26)));
        play.add_css_class("big-play");
        self.playlist_play.set(Some(&play));
        self.click(&play, |s| {
            let ids = s.visible_songs();
            let same = !s.on_tv() && s.player.borrow().tracks == ids;
            if same
                || s.playlist_play
                    .upgrade()
                    .is_some_and(|b| b.has_css_class("pulsing"))
            {
                s.toggle_play();
            } else {
                s.play(ids, 0);
            }
        });
        actions.append(&play);
        let downloaded = tracks
            .iter()
            .all(|i| self.catalog.borrow().downloaded.contains(i));
        let download = ui::icon_button(
            if downloaded {
                Icon::CheckCircle2
            } else {
                Icon::ArrowDownToLine
            },
            if !self.demo {
                if downloaded {
                    "Gestionar descargas"
                } else {
                    "Descargar playlist"
                }
            } else if downloaded {
                "Quitar descargas de muestra"
            } else {
                "Descargar playlist de muestra"
            },
        );
        download.set_sensitive(!tracks.is_empty());
        self.click(&download, move |s| s.change_downloads(&tracks));
        if self.demo || self.connected() {
            actions.append(&download);
        }
        let shuffle = ui::icon_button(Icon::Shuffle, "Reproducir aleatorio");
        self.click(&shuffle, |s| {
            let tracks = s.visible_songs();
            if !tracks.is_empty() {
                if !s.on_tv() {
                    s.player.borrow_mut().queue.shuffle = 1;
                }
                let i = glib::random_int() as usize % tracks.len();
                s.play(tracks, i);
            }
        });
        actions.append(&shuffle);
        let active = self.browser.borrow().selected.is_some();
        let select = ui::icon_button(
            Icon::ListChecks,
            if active {
                "Salir de selección"
            } else {
                "Seleccionar canciones"
            },
        );
        if active {
            select.add_css_class("accent");
        }
        self.click(&select, move |s| s.selection_mode(!active));
        actions.append(&select);
        let options = menu("Más opciones de la playlist");
        let pop = gtk::Popover::new();
        let choices = column(2);
        self.option(&choices, &pop, "Añadir canciones", Icon::Plus, move |s| {
            s.navigate(View::AddSongs(index))
        });
        if self.connected() {
            self.option(
                &choices,
                &pop,
                "Compartir playlist",
                Icon::Share2,
                move |s| s.navigate(View::ShareList(index)),
            );
        }
        if index != FAVORITES {
            if let Some(key) = self.catalog.borrow().remote_list(index) {
                self.option(
                    &choices,
                    &pop,
                    "Portada y privacidad",
                    Icon::Pencil,
                    move |s| s.playlist_privacy(index, key),
                );
            }
            self.option(
                &choices,
                &pop,
                "Renombrar o cambiar portada",
                Icon::Pencil,
                move |s| s.navigate(View::EditList(Some(index), vec![])),
            );
            self.option(
                &choices,
                &pop,
                "Eliminar playlist",
                Icon::Trash2,
                move |s| s.confirm_delete(index),
            );
        }
        pop.set_child(Some(&choices));
        options.set_popover(Some(&pop));
        actions.append(&options);
        let spacer = row(0);
        spacer.set_hexpand(true);
        actions.append(&spacer);
        let filter = ui::search("Filtrar canciones…");
        filter.set_text(&self.browser.borrow().query);
        filter.set_width_chars(1);
        filter.set_max_width_chars(1);
        filter.set_width_request(match self.layout.get().center {
            0..540 => 120,
            540..600 => 208,
            _ => 320,
        });
        filter.add_css_class("playlist-search");
        actions.append(&filter);
        page.append(&actions);
        let results = column(20);
        self.playlist_results(index, &results);
        page.append(&results);
        let sync = move |has_results: bool| {
            play.set_sensitive(has_results);
            shuffle.set_sensitive(has_results);
            select.set_sensitive(active || has_results);
        };
        sync(!self.song_rows.borrow().is_empty());
        let weak = Rc::downgrade(self);
        filter.connect_changed(move |entry| {
            if let Some(s) = weak.upgrade() {
                s.browser.borrow_mut().query = entry.text().to_string();
                s.browser.borrow_mut().page = 0;
                s.playlist_results(index, &results);
                sync(!s.song_rows.borrow().is_empty());
            }
        });
    }

    pub(super) fn playlist_results(self: &Rc<Self>, index: usize, results: &gtk::Box) {
        clear(results);
        let hits: std::collections::HashSet<_> = self
            .catalog
            .borrow()
            .matches(&self.browser.borrow().query)
            .into_iter()
            .collect();
        let ids = self
            .catalog
            .borrow()
            .tracks(index)
            .iter()
            .copied()
            .filter(|id| hits.contains(id))
            .collect();
        self.songs(results, ids);
        if self.catalog.borrow().tracks(index).is_empty() {
            let add = ui::button(
                "Añadir canciones",
                Some(Icon::Plus),
                Variant::Primary,
                Size::Medium,
            );
            self.link(&add, View::AddSongs(index));
            results.append(&add);
        }
    }

    fn option(
        self: &Rc<Self>,
        parent: &gtk::Box,
        pop: &gtk::Popover,
        title: &str,
        icon: Icon,
        action: impl Fn(&Rc<Self>) + 'static,
    ) {
        let line = row(10);
        line.append(&icon.image(16));
        line.append(&label(title, "secondary"));
        let button = gtk::Button::builder()
            .css_classes(["option"])
            .child(&line)
            .build();
        button.update_property(&[Property::Label(title)]);
        button.connect_clicked(glib::clone!(
            #[weak]
            pop,
            move |_| pop.popdown()
        ));
        self.click(&button, action);
        parent.append(&button);
    }

    pub(super) fn song_menu(
        self: &Rc<Self>,
        id: usize,
        playlist: Option<usize>,
    ) -> gtk::MenuButton {
        let button = menu(&format!(
            "Opciones de {}",
            self.catalog.borrow().media[id].title
        ));
        let weak = Rc::downgrade(self);
        button.set_create_popup_func(move |menu| {
            let Some(s) = weak.upgrade() else { return };
            let catalog = s.catalog.borrow();
            let t = &catalog.media[id];
            let pop = gtk::Popover::new();
            let list = column(0);
            let intro = text(&t.title, "entry-title");
            intro.set_max_width_chars(26);
            list.append(&intro);
            list.append(&label(
                &format!("{} · {}", t.artist, model::time(t.seconds)),
                "entry-subtitle",
            ));
            s.option(
                &list,
                &pop,
                "Reproducir a continuación",
                Icon::CornerDownRight,
                move |s| s.change_player(|p| p.play_next(id)),
            );
            s.option(&list, &pop, "Añadir a la cola", Icon::ListPlus, move |s| {
                s.enqueue(&[id])
            });
            s.option(
                &list,
                &pop,
                if s.catalog.borrow().liked(id) {
                    "Quitar de favoritas"
                } else {
                    "Añadir a favoritas"
                },
                Icon::Heart,
                move |s| s.toggle_member(FAVORITES, id),
            );
            s.option(&list, &pop, "Guardar en playlist", Icon::Plus, move |s| {
                s.navigate(View::Save(vec![id]))
            });
            if t.path.is_some() && !s.demo {
                s.option(
                    &list,
                    &pop,
                    "Analizar duración y pausas",
                    Icon::Info,
                    move |s| s.inspect_local(id, None),
                );
            }
            if catalog.shared(id).is_some() {
                if s.connected() {
                    s.option(
                        &list,
                        &pop,
                        "Editar información musical",
                        Icon::Pencil,
                        move |s| s.edit_metadata(id),
                    );
                }
                s.option(
                    &list,
                    &pop,
                    "Compartir con un amigo",
                    Icon::Share2,
                    move |s| s.navigate(View::ShareTrack(id)),
                );
                if s.in_jam() {
                    s.option(&list, &pop, "Proponer en la Jam", Icon::Radio, move |s| {
                        s.suggest(id)
                    });
                }
            }
            let artist = t.artist.clone();
            let album = View::Album(t.artist.clone(), t.album.clone());
            s.option(&list, &pop, "Ver artista", Icon::User, move |s| {
                s.navigate(View::Artist(artist.clone()))
            });
            s.option(&list, &pop, "Ver álbum", Icon::Disc3, move |s| {
                s.navigate(album.clone())
            });
            if s.demo
                || catalog
                    .cloud
                    .tracks
                    .get(&id)
                    .is_some_and(|t| t.yt.is_some())
            {
                s.option(
                    &list,
                    &pop,
                    if !s.demo {
                        if catalog.downloaded.contains(&id) {
                            "Gestionar descarga"
                        } else {
                            "Descargar"
                        }
                    } else if s.catalog.borrow().downloaded.contains(&id) {
                        "Quitar descarga de muestra"
                    } else {
                        "Descargar en la muestra"
                    },
                    Icon::Download,
                    move |s| s.change_downloads(&[id]),
                );
            }
            if let Some(index) = playlist {
                if s.browser.borrow().query.is_empty() {
                    for (step, caption, icon) in [
                        (-1, "Subir una posición", Icon::ChevronUp),
                        (1, "Bajar una posición", Icon::ChevronDown),
                    ] {
                        let c = s.catalog.borrow();
                        let tracks = c.tracks(index);
                        if let Some(pos) = tracks
                            .iter()
                            .position(|&i| i == id)
                            .and_then(|i| i.checked_add_signed(step))
                            && let Some(&target) = tracks.get(pos)
                        {
                            s.option(&list, &pop, caption, icon, move |s| {
                                s.move_track(index, id, target)
                            });
                        }
                    }
                }
                s.option(
                    &list,
                    &pop,
                    "Quitar de esta playlist",
                    Icon::Trash2,
                    move |s| s.confirm_removal(Some(index), vec![id]),
                );
            } else if matches!(*s.view.borrow(), View::Library | View::Downloads) {
                s.option(
                    &list,
                    &pop,
                    "Eliminar de la biblioteca",
                    Icon::Trash2,
                    move |s| s.confirm_removal(None, vec![id]),
                );
            }
            // Re-evaluate favorite/download status every time the menu opens.
            pop.connect_closed(glib::clone!(
                #[weak]
                menu,
                move |_| menu.set_popover(gtk::Popover::NONE)
            ));
            let viewport = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(PolicyType::Never)
                .max_content_height(340)
                .propagate_natural_height(true)
                .child(&list)
                .build();
            pop.set_child(Some(&viewport));
            menu.set_popover(Some(&pop));
        });
        button
    }

    pub(super) fn enqueue(self: &Rc<Self>, ids: &[usize]) {
        self.change_player(|p| {
            for &id in ids {
                p.append(id)
            }
        });
    }

    pub(super) fn change_downloads(self: &Rc<Self>, ids: &[usize]) {
        if !self.demo {
            self.transfer_selection(ids);
            return;
        }
        self.catalog.borrow_mut().toggle_downloads(ids);
        self.selection_mode(false);
    }

    pub(super) fn confirm_removal(self: &Rc<Self>, playlist: Option<usize>, ids: Vec<usize>) {
        let (title, details) = if playlist.is_some() {
            (
                "Quitar de la playlist",
                "La biblioteca y las demás playlists se conservan.",
            )
        } else if !self.demo {
            (
                "Quitar de la biblioteca",
                "Se quitarán de la biblioteca nativa y sus playlists. Se conservan los archivos y la cola.",
            )
        } else {
            (
                "Eliminar de la biblioteca",
                "También se quitarán de tus playlists y descargas de muestra. La cola actual se conserva.",
            )
        };
        let weak = Rc::downgrade(self);
        ui::confirm(
            &self.root,
            title,
            &format!("Canciones seleccionadas: {}. {details}", ids.len()),
            "Quitar",
            move || {
                if let Some(s) = weak.upgrade() {
                    if let Some(index) = playlist {
                        s.catalog.borrow_mut().remove(index, &ids);
                    } else {
                        s.catalog.borrow_mut().remove_library(&ids);
                    }
                    s.persist();
                    s.selection_mode(false);
                    s.update_transport();
                }
            },
        );
    }

    fn confirm_delete(self: &Rc<Self>, id: usize) {
        let title = self.catalog.borrow().lists[&id].title.clone();
        let weak = Rc::downgrade(self);
        ui::confirm(
            &self.root,
            "Eliminar playlist",
            &format!("¿Eliminar «{title}»? Tus canciones se conservarán en la biblioteca."),
            "Eliminar",
            move || {
                if let Some(s) = weak.upgrade()
                    && s.catalog.borrow_mut().delete(id)
                {
                    s.history.borrow_mut().retain(|(v,_)|!matches!(v,View::Playlist(i)|View::EditList(Some(i),_)|View::AddSongs(i) if *i==id));
                    s.view.replace(View::Library);
                    s.browser.take();
                    s.persist();
                    s.show_page();
                }
            },
        );
    }

    fn move_track(self: &Rc<Self>, index: usize, id: usize, target: usize) {
        self.catalog.borrow_mut().reorder(index, id, target);
        self.persist();
        self.page(false);
    }

    pub(super) fn attach_list_drag(self: &Rc<Self>, button: &gtk::Button, index: usize) {
        if index == FAVORITES {
            return;
        }
        let drag = gtk::DragSource::new();
        drag.set_actions(gdk::DragAction::MOVE);
        drag.set_content(Some(&gdk::ContentProvider::for_value(
            &format!("ritmiq-list:{index}").to_value(),
        )));
        button.add_controller(drag);
        let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
        let weak = Rc::downgrade(self);
        target.connect_drop(move |_, v, _, _| {
            let Some(s) = weak.upgrade() else {
                return false;
            };
            let Ok(key) = v.get::<String>() else {
                return false;
            };
            let Some(from) = key
                .strip_prefix("ritmiq-list:")
                .and_then(|i| i.parse().ok())
            else {
                return false;
            };
            s.catalog.borrow_mut().move_list(from, index);
            s.persist();
            s.navigation();
            if matches!(*s.view.borrow(), View::Library | View::Home | View::Profile) {
                s.page(false);
            }
            true
        });
        button.add_controller(target);
    }

    pub(super) fn attach_reorder(self: &Rc<Self>, line: &gtk::Box, playlist: usize, id: usize) {
        let drag = gtk::DragSource::new();
        drag.set_actions(gdk::DragAction::MOVE);
        // Distinct type from the queue's u32 positions.
        drag.set_content(Some(&gdk::ContentProvider::for_value(
            &(id as u64).to_value(),
        )));
        line.add_controller(drag);
        let drop = gtk::DropTarget::new(u64::static_type(), gdk::DragAction::MOVE);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, v, _, _| {
            if let (Ok(from), Some(s)) = (v.get::<u64>(), weak.upgrade()) {
                s.move_track(playlist, from as usize, id);
                true
            } else {
                false
            }
        });
        line.add_controller(drop);
    }

    pub(super) fn back_button(self: &Rc<Self>) -> gtk::Button {
        let b = ui::button(
            "Atrás",
            Some(Icon::ChevronLeft),
            Variant::Subtle,
            Size::Small,
        );
        b.set_halign(Align::Start);
        b.add_css_class("back");
        self.click(&b, |s| s.back());
        b
    }

    pub(super) fn save_tracks(self: &Rc<Self>, page: &gtk::Box, ids: Vec<usize>) {
        page.append(&self.back_button());
        page.append(&heading("Guardar en playlist", 2));
        let title = if ids.len() == 1 {
            self.catalog.borrow().media[ids[0]].title.clone()
        } else {
            format!("{} canciones", ids.len())
        };
        page.append(&text(&title, "secondary"));
        let new = ui::button(
            "Nueva playlist",
            Some(Icon::Plus),
            Variant::Primary,
            Size::Medium,
        );
        self.link(&new, View::EditList(None, ids.clone()));
        page.append(&new);
        let lists = column(4);
        let cat = self.catalog.borrow();
        for &index in cat.list_ids() {
            let list = &cat.lists[&index];
            let all = ids.iter().all(|id| list.tracks.contains(id));
            let line = row(12);
            line.append(&self.list_art(index, 36));
            line.append(&text(&list.title, "entry-title"));
            line.append(&if all { Icon::Check } else { Icon::Plus }.image(18));
            let b = gtk::Button::builder()
                .child(&line)
                .css_classes(["option"])
                .build();
            name(&b, &list.title);
            b.set_sensitive(!all || ids.len() == 1);
            let tracks = ids.clone();
            self.click(&b, move |s| {
                s.catalog.borrow_mut().toggle(index, &tracks);
                s.persist();
                s.back();
                s.update_transport();
            });
            lists.append(&b);
        }
        page.append(&lists);
    }

    pub(super) fn edit_list(self: &Rc<Self>, page: &gtk::Box, id: Option<usize>, ids: Vec<usize>) {
        page.append(&self.back_button());
        page.append(&heading(
            if id.is_some() {
                "Editar playlist"
            } else {
                "Nueva playlist"
            },
            2,
        ));
        let entry = gtk::Entry::builder()
            .placeholder_text("Nombre de la playlist")
            .css_classes(["search", "list-name"])
            .max_length(80)
            .build();
        entry.update_property(&[Property::Label("Nombre de la playlist")]);
        let list = id.and_then(|i| self.catalog.borrow().lists.get(&i).cloned());
        if let Some(list) = &list {
            entry.set_text(&list.title);
        }
        page.append(&entry);
        page.append(&label("Portada", "secondary"));
        let art = Rc::new(Cell::new(list.as_ref().and_then(|p| p.art)));
        let options = gtk::FlowBox::builder()
            .min_children_per_line(3)
            .max_children_per_line(8)
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(4)
            .row_spacing(4)
            .build();
        let mut first = None;
        for i in std::iter::once(None).chain((0..32).map(Some)) {
            let button = gtk::ToggleButton::builder()
                .css_classes(["art-choice"])
                .build();
            if let Some(i) = i {
                button.set_child(Some(&self.cover(i, 60)));
            } else {
                button.set_child(Some(&Icon::Music.image(32)));
            }
            button.set_group(first.as_ref());
            first.get_or_insert_with(|| button.clone());
            button.set_active(art.get() == i);
            let selected = art.clone();
            button.connect_toggled(move |b| {
                if b.is_active() {
                    selected.set(i)
                }
            });
            let title = i.map_or_else(
                || "Sin portada".to_string(),
                |i| format!("Portada {}", i + 1),
            );
            button.update_property(&[Property::Label(&title)]);
            options.append(&button);
        }
        page.append(&options);
        let error = label("", "error");
        error.set_visible(false);
        page.append(&error);
        let submit = ui::button("Guardar", Some(Icon::Check), Variant::Primary, Size::Medium);
        submit.add_css_class("save-list");
        entry.connect_activate(glib::clone!(
            #[weak]
            submit,
            move |_| submit.emit_clicked()
        ));
        self.click(&submit, move |s| {
            let result = s
                .catalog
                .borrow_mut()
                .edit(id, &entry.text(), art.get(), &ids);
            match result {
                Err(message) => {
                    error.set_text(message);
                    error.set_visible(true);
                }
                Ok(index) => {
                    s.persist();
                    if id.is_some() {
                        s.back();
                    } else {
                        if matches!(s.history.borrow().last(), Some((View::Save(_), _))) {
                            s.history.borrow_mut().pop();
                        }
                        s.browser.take();
                        s.view.replace(View::Playlist(index));
                        s.show_page();
                    }
                }
            }
        });
        page.append(&submit);
    }

    pub(super) fn add_songs(self: &Rc<Self>, page: &gtk::Box, id: usize) {
        page.append(&self.back_button());
        page.append(&heading("Añadir canciones", 2));
        let query = ui::search("Buscar canciones…");
        page.append(&query);
        let rows = column(4);
        self.add_results(&rows, id, "");
        let weak = Rc::downgrade(self);
        query.connect_changed(glib::clone!(
            #[weak]
            rows,
            move |e| {
                if let Some(s) = weak.upgrade() {
                    s.add_results(&rows, id, &e.text());
                }
            }
        ));
        page.append(&rows);
    }
    fn add_results(self: &Rc<Self>, rows: &gtk::Box, id: usize, query: &str) {
        clear(rows);
        let cat = self.catalog.borrow();
        let existing: std::collections::HashSet<_> = cat.tracks(id).iter().copied().collect();
        let ids = cat
            .matches(query)
            .into_iter()
            .filter(|i| (self.demo || cat.library.contains(i)) && !existing.contains(i))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            rows.append(&label("No hay más canciones disponibles.", "secondary"));
        } else if ids.len() > 80 {
            let wrapper = scroll("add-results");
            let list = virtual_rows(self, ids, move |s, &i| s.add_button(id, i).upcast());
            wrapper.set_child(Some(&list));
            rows.append(&wrapper);
        } else {
            for i in ids {
                rows.append(&self.add_button(id, i));
            }
        }
    }
    fn add_button(self: &Rc<Self>, id: usize, i: usize) -> gtk::Button {
        let cat = self.catalog.borrow();
        let t = &cat.media[i];
        let line = self.track(i, 44);
        line.append(&Icon::Plus.image(18));
        let button = gtk::Button::builder()
            .child(&line)
            .css_classes(["option"])
            .build();
        name(&button, &format!("Añadir {}", t.title));
        if cat.tracks(id).contains(&i) {
            button.set_sensitive(false);
            button.set_child(Some(&label("Añadida", "secondary")));
        }
        self.click(
            &button,
            glib::clone!(
                #[weak]
                button,
                move |s| {
                    s.catalog.borrow_mut().add(id, &[i]);
                    s.persist();
                    button.set_sensitive(false);
                    button.set_child(Some(&label("Añadida", "secondary")));
                    s.update_transport();
                }
            ),
        );
        button
    }
}
