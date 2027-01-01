use super::*;

enum QueueEntry {
    Header(&'static str),
    Track(usize, usize),
    Actions(usize),
}
#[cfg(test)]
use super::community::capture as frames;

#[cfg(test)]
fn find<T: IsA<gtk::Widget>>(
    widget: &impl IsA<gtk::Widget>,
    matches: &impl Fn(&T) -> bool,
) -> Option<T> {
    if let Ok(w) = widget.clone().upcast::<gtk::Widget>().downcast::<T>()
        && matches(&w)
    {
        return Some(w);
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(result) = find(&w, matches) {
            return Some(result);
        }
        child = w.next_sibling();
    }
    None
}

#[cfg(test)]
impl Shell {
    pub(super) fn exercise_large_lists(self: &Rc<Self>) {
        let win = gtk::Window::builder()
            .decorated(false)
            .default_width(1280)
            .default_height(800)
            .child(&self.root)
            .build();
        self.navigate(View::Home);
        {
            let mut p = self.player.borrow_mut();
            p.play((0..1065).collect(), 0);
            p.playing = false;
        }
        win.present();
        frames::settle(&self.root);
        self.toggle_panel(Panel::Queue);
        frames::settle(&self.root);
        let queue = find::<gtk::ListView>(&self.queue, &|_| true).unwrap();
        assert_eq!(queue.model().unwrap().n_items(), 1067);
        assert!(
            find::<gtk::Button>(&queue, &|b| b.tooltip_text().as_deref()
                == Some("Reproducir Canción 1064"))
            .is_none()
        );
        queue.scroll_to(1066, gtk::ListScrollFlags::FOCUS, None);
        frames::settle(&self.root);
        assert!(
            find::<gtk::Button>(&queue, &|b| b.tooltip_text().as_deref()
                == Some("Reproducir Canción 1064"))
            .is_some()
        );
        self.toggle_panel(Panel::Queue);
        self.navigate(View::AddSongs(1));
        frames::settle(&self.root);
        let list = find::<gtk::ListView>(&self.main, &|v| v.has_css_class("virtual")).unwrap();
        assert_eq!(list.model().unwrap().n_items(), 1015);
        assert!(list.height() > 100);
        let entry = find::<gtk::Entry>(&self.main, &|_| true).unwrap();
        entry.set_text("Canción 1064");
        frames::settle(&self.root);
        find::<gtk::Button>(&self.main, &|b| {
            b.tooltip_text().as_deref() == Some("Añadir Canción 1064")
        })
        .unwrap()
        .emit_clicked();
        assert_eq!(self.catalog.borrow().tracks(1).last(), Some(&1064));
        for (i, t) in self.catalog.borrow_mut().media.iter_mut().enumerate() {
            t.artist = format!("Artista {i}");
        }
        self.navigate(View::Library);
        self.browser.borrow_mut().tab = Tab::Artists;
        self.page(true);
        frames::settle(&self.root);
        let list = find::<gtk::ListView>(&self.main, &|v| v.has_css_class("virtual")).unwrap();
        assert_eq!(list.model().unwrap().n_items(), 1065);
        assert!(list.height() > 100);
        win.set_child(gtk::Widget::NONE);
        win.destroy();
    }
}

#[cfg(test)]
#[test]
fn queue_preserves_positions_and_duplicate_tracks() {
    let input = [8, 1, 1, 3, 7, 5];
    for current in 0..input.len() {
        let entries = queue_entries(&input, current);
        let positions = entries
            .iter()
            .filter_map(|row| match row {
                QueueEntry::Track(i, t) => {
                    assert_eq!(input[*i], *t);
                    Some(*i)
                }
                QueueEntry::Actions(count) => {
                    assert_eq!(*count, input.len() - current - 1);
                    None
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            positions,
            (current..input.len())
                .chain((0..current).rev())
                .collect::<Vec<_>>()
        );
    }
}
fn queue_entries(tracks: &[usize], current: usize) -> Vec<QueueEntry> {
    let mut entries = vec![
        QueueEntry::Header("SONANDO AHORA"),
        QueueEntry::Track(current, tracks[current]),
        QueueEntry::Actions(tracks.len() - current - 1),
    ];
    entries.extend(
        tracks
            .iter()
            .enumerate()
            .skip(current + 1)
            .map(|(i, &t)| QueueEntry::Track(i, t)),
    );
    if current > 0 {
        entries.push(QueueEntry::Header("REPRODUCIDAS"));
        entries.extend(
            tracks[..current]
                .iter()
                .enumerate()
                .rev()
                .map(|(i, &t)| QueueEntry::Track(i, t)),
        );
    }
    entries
}

impl Shell {
    pub(super) fn draw_panels(self: &Rc<Self>) {
        self.listening.detach();
        let layout = self.layout.get();
        self.lyrics.borrow_mut().clear();
        self.lyric_times.take();
        self.lyric_active.take();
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
            let entries = queue_entries(&p.tracks, current);
            let render = move |s: &Rc<Self>, entry: &QueueEntry| s.queue_entry(entry, current);
            if p.tracks.len() > 80 {
                let rows = virtual_rows(self, entries, render);
                rows.add_css_class("panel-body");
                wrapper.set_child(Some(&rows));
                self.queue.append(&wrapper);
                return;
            }
            for entry in &entries {
                list.append(&render(self, entry));
            }
        }
        wrapper.set_child(Some(&list));
        self.queue.append(&wrapper);
    }
    fn queue_entry(self: &Rc<Self>, entry: &QueueEntry, current: usize) -> gtk::Widget {
        match *entry {
            QueueEntry::Header(title) => label(title, "eyebrow").upcast(),
            QueueEntry::Track(i, t) => self.queue_row(i, t, current).upcast(),
            QueueEntry::Actions(count) => {
                let actions = row(4);
                actions.append(&text(&format!("A CONTINUACIÓN ({count})"), "eyebrow"));
                let clear = ui::button("Vaciar", None, ui::Variant::Ghost, ui::Size::Small);
                clear.set_sensitive(count > 0);
                self.click(&clear, |s| s.change_player(Player::clear_upcoming));
                actions.append(&clear);
                actions.upcast()
            }
        }
    }

    fn queue_row(self: &Rc<Self>, i: usize, id: usize, current: usize) -> gtk::Box {
        let line = row(4);
        line.add_css_class("queue-item");
        if i == current {
            line.add_css_class("current");
        } else if i < current {
            line.add_css_class("past");
        }
        let song = gtk::Button::builder()
            .child(&self.track(id, 36))
            .hexpand(true)
            .build();
        let catalog = self.catalog.borrow();
        name(&song, &format!("Reproducir {}", catalog.media[id].title));
        self.click(&song, move |s| {
            if s.on_tv() {
                s.play(vec![id], 0)
            } else {
                s.change_player(|p| p.select(i))
            }
        });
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
            self.load_lyrics(id, &list);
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
                self.lyric_times.borrow_mut().push(i as u64 * 3000);
                list.append(&button);
            }
        } else {
            if !self.demo {
                self.now_playing(&list, id);
            }
            list.append(&label("ACERCA DEL ARTISTA", "eyebrow"));
            let hero = gtk::Overlay::builder()
                .height_request(200)
                .overflow(gtk::Overflow::Hidden)
                .css_classes(["artist-cover"])
                .build();
            let image = self.artist_picture(if self.demo { 0 } else { id });
            hero.add_overlay(&image);
            if self.demo || catalog.cloud.tracks.contains_key(&id) {
                if !self.demo {
                    hero.add_css_class("artist-gradient");
                    let fallback = self.cloud_cover(id, 170);
                    fallback.set_halign(Align::Center);
                    fallback.set_valign(Align::Center);
                    hero.set_child(Some(&fallback));
                }
                list.append(&hero);
            }
            let artist = gtk::Button::builder()
                .child(&text(&format!("{}  ›", track.artist), "section-title"))
                .build();
            self.link(&artist, View::Artist(track.artist.clone()));
            list.append(&artist);
            if catalog.cloud.tracks.contains_key(&id) {
                self.artist_info(&list, &track.artist);
            }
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
