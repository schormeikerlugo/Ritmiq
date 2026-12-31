use super::*;

impl Shell {
    pub(super) fn draw_panels(self: &Rc<Self>) {
        let layout = self.layout.get();
        self.lyrics.borrow_mut().clear();
        clear(&self.queue);
        clear(&self.detail);
        self.queue
            .set_width_request(if layout.queue { QUEUE } else { 0 });
        self.detail.set_width_request(if layout.detail.is_some() {
            NOW_PLAYING
        } else {
            0
        });
        if layout.queue {
            self.draw_queue();
        }
        if let Some(panel) = layout.detail {
            self.draw_detail(panel);
        }
    }

    fn panel_header(self: &Rc<Self>, title: &str, panel: Panel) -> gtk::Box {
        let header = row(12);
        header.add_css_class("panel-header");
        header.append(&text(title, "panel-title"));
        let close = ui::icon_button(Icon::X, "Cerrar panel");
        self.click(&close, move |s| s.toggle_panel(panel));
        header.append(&close);
        header
    }

    fn draw_queue(self: &Rc<Self>) {
        self.queue
            .append(&self.panel_header("Cola de reproducción", Panel::Queue));
        let wrapper = scroll("queue-body");
        let list = column(4);
        list.add_css_class("panel-body");
        let p = self.player.borrow();
        let current = p.queue.index as usize;
        if p.tracks.is_empty() {
            list.append(&label("La cola está vacía", "secondary"));
        } else {
            list.append(&label("SONANDO AHORA", "eyebrow"));
            list.append(&self.queue_row(current, p.tracks[current], current));
            let count = p.tracks.len() - current - 1;
            let actions = row(4);
            actions.append(&text(&format!("A CONTINUACIÓN ({count})"), "eyebrow"));
            let clear = ui::button("Vaciar", None, ui::Variant::Ghost, ui::Size::Small);
            clear.set_sensitive(count > 0);
            self.click(&clear, |s| s.change_player(Player::clear_upcoming));
            actions.append(&clear);
            list.append(&actions);
            for i in current + 1..p.tracks.len() {
                list.append(&self.queue_row(i, p.tracks[i], current));
            }
            if current > 0 {
                list.append(&label("REPRODUCIDAS", "eyebrow"));
                for i in (0..current).rev() {
                    list.append(&self.queue_row(i, p.tracks[i], current));
                }
            }
        }
        wrapper.set_child(Some(&list));
        self.queue.append(&wrapper);
    }

    fn queue_row(self: &Rc<Self>, i: usize, id: usize, current: usize) -> gtk::Box {
        let line = row(4);
        line.add_css_class("queue-item");
        if i == current {
            line.add_css_class("current");
        }
        let song = gtk::Button::builder()
            .child(&self.track(id, 36))
            .hexpand(true)
            .build();
        let catalog = self.catalog.borrow();
        name(&song, &format!("Reproducir {}", catalog.media[id].title));
        self.click(&song, move |s| s.change_player(|p| p.select(i)));
        line.append(&song);
        line.append(&label(&model::time(catalog.media[id].seconds), "secondary"));
        if i > current {
            let remove = ui::icon_button(Icon::X, "Quitar de la cola");
            remove.set_child(Some(&Icon::X.image(14)));
            self.click(&remove, move |s| s.change_player(|p| p.remove(i)));
            line.append(&remove);
            let drag = gtk::DragSource::new();
            drag.set_actions(gdk::DragAction::MOVE);
            drag.set_content(Some(&gdk::ContentProvider::for_value(
                &(i as u32).to_value(),
            )));
            line.add_controller(drag);
            let target = gtk::DropTarget::new(u32::static_type(), gdk::DragAction::MOVE);
            let weak = Rc::downgrade(self);
            target.connect_drop(move |_, v, _, _| {
                if let (Ok(from), Some(s)) = (v.get::<u32>(), weak.upgrade()) {
                    s.change_player(|p| p.move_upcoming(from as usize, i));
                    true
                } else {
                    false
                }
            });
            line.add_controller(target);
        }
        line
    }

    fn draw_detail(self: &Rc<Self>, panel: Panel) {
        let Some(id) = self.player.borrow().current() else {
            return;
        };
        let catalog = self.catalog.borrow();
        let track = &catalog.media[id];
        let lyrics = panel == Panel::Lyrics;
        self.detail
            .append(&self.panel_header(if lyrics { "Letra" } else { &track.album }, panel));
        let list = column(12);
        list.add_css_class("panel-body");
        if lyrics && !self.demo {
            list.append(&label(
                "Letra no disponible para este archivo.",
                "secondary",
            ));
        } else if lyrics {
            for i in 0..track.seconds.div_ceil(3) as usize {
                let caption = format!(
                    "Línea de prueba {} · {}",
                    i + 1,
                    TRACKS[i % TRACKS.len()].title
                );
                let line = label(&caption, "lyric");
                line.set_wrap(true);
                let button = gtk::Button::builder()
                    .child(&line)
                    .css_classes(["lyric-line"])
                    .build();
                self.click(&button, move |s| s.seek((i * 3) as u64));
                self.lyrics.borrow_mut().push(button.clone());
                list.append(&button);
            }
        } else {
            list.append(&label("ACERCA DEL ARTISTA", "eyebrow"));
            let hero = gtk::Overlay::builder()
                .height_request(200)
                .overflow(gtk::Overflow::Hidden)
                .css_classes(["artist-cover"])
                .build();
            let image = gtk::Picture::builder()
                .paintable(&self.covers[23])
                .content_fit(gtk::ContentFit::Cover)
                .build();
            hero.add_overlay(&image);
            if self.demo {
                list.append(&hero);
            }
            let artist = gtk::Button::builder()
                .child(&text(&format!("{}  ›", track.artist), "section-title"))
                .build();
            self.link(&artist, View::Artist(track.artist.clone()));
            list.append(&artist);
            if self.demo {
                list.append(&label("249 K oyentes · Datos de muestra", "secondary"));
                let bio = label(
                    "Proyecto de música electrónica de la costa. En su primer disco experimentó con teclados analógicos y sonidos de la ciudad.",
                    "secondary",
                );
                bio.set_wrap(true);
                list.append(&bio);
            }
            list.append(&label("TUS CANCIONES DE ESTE ARTISTA", "eyebrow"));
            for i in catalog.artist_tracks(&track.artist) {
                let t = &catalog.media[i];
                let song = gtk::Button::builder().child(&self.track(i, 44)).build();
                name(&song, &format!("Reproducir {}", t.title));
                self.click(&song, move |s| s.play(vec![i], 0));
                list.append(&song);
            }
        }
        let wrapper = scroll("detail-body");
        wrapper.set_child(Some(&list));
        if lyrics {
            let weak = Rc::downgrade(self);
            wrapper.vadjustment().connect_changed(move |_| {
                // GtkViewport updates the adjustment *before* allocating the
                // lyric rows. Resolve the active row once allocation is done.
                let weak = weak.clone();
                glib::idle_add_local_once(move || {
                    if let Some(s) = weak.upgrade()
                        && let Some(line) = s
                            .lyrics
                            .borrow()
                            .iter()
                            .find(|line| line.has_css_class("active-line"))
                    {
                        s.center_line(line);
                    }
                });
            });
        }
        self.detail.append(&wrapper);
    }
}
