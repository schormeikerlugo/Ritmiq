use super::*;
use catalog::{Album, album_tracks, albums, artist_tracks};
use ui::{Size, Variant};

impl Shell {
    pub(super) fn discovery_links(self: &Rc<Self>, page: &gtk::Box, query: &str) {
        let query = model::fold(query);
        if query.is_empty() {
            return;
        }
        let links = row(8);
        let mut artist = false;
        let mut album = false;
        for t in TRACKS {
            if !artist && model::fold(t.artist).contains(&query) {
                let button = ui::button(t.artist, Some(Icon::User), Variant::Subtle, Size::Small);
                self.link(&button, View::Artist(t.artist));
                links.append(&button);
                artist = true;
            }
            if !album && model::fold(t.album).contains(&query) {
                let button = ui::button(t.album, Some(Icon::Disc3), Variant::Subtle, Size::Small);
                self.link(&button, View::Album(t.artist, t.album));
                links.append(&button);
                album = true;
            }
        }
        if artist || album {
            page.append(&links);
        }
    }

    fn music_actions(
        self: &Rc<Self>,
        tracks: Vec<usize>,
        artist: &'static str,
        album: Option<&'static str>,
    ) -> gtk::Box {
        let actions = row(8);
        actions.add_css_class("release-actions");
        let start = ui::button(
            "Reproducir",
            Some(Icon::Play),
            Variant::Primary,
            Size::Medium,
        );
        start.set_sensitive(!tracks.is_empty());
        self.click(&start, move |s| s.play(tracks.clone(), 0));
        actions.append(&start);
        let keys = album.map_or_else(|| albums(artist), |title| vec![(artist, title)]);
        let all_saved = keys
            .iter()
            .all(|&key| self.catalog.borrow().saved_album(key).is_some());
        let caption = match (all_saved, album) {
            (true, Some(_)) => "Abrir playlist",
            (true, None) => "Ver playlists",
            (false, Some(_)) => "Guardar como playlist",
            (false, None) => "Guardar discografía",
        };
        let save = ui::button(
            caption,
            Some(if all_saved { Icon::Check } else { Icon::Plus }),
            Variant::Subtle,
            Size::Medium,
        );
        save.set_sensitive(!keys.is_empty());
        self.click(&save, move |s| {
            let mut first = None;
            for &key in &keys {
                let id = s.catalog.borrow_mut().save_album(key);
                first.get_or_insert(id);
            }
            if keys.len() == 1 {
                if let Some(id) = first {
                    s.navigate(View::Playlist(id));
                }
            } else {
                s.navigate(View::Library);
            }
        });
        actions.append(&save);
        actions
    }

    pub(super) fn artist(self: &Rc<Self>, page: &gtk::Box, artist: &'static str) {
        let mut tracks = artist_tracks(artist);
        let Some(&seed) = tracks.first() else {
            page.append(&self.back_button());
            page.append(&label("Artista sin canciones.", "secondary"));
            return;
        };
        tracks.sort_by_key(|&id| std::cmp::Reverse(model::PLAYS[id]));
        let hero = gtk::Overlay::builder()
            .height_request(260)
            .overflow(gtk::Overflow::Hidden)
            .css_classes(["artist-hero"])
            .build();
        let cover = gtk::Picture::builder()
            .paintable(&self.covers[(23 + seed) % 32])
            .content_fit(gtk::ContentFit::Cover)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        hero.add_overlay(&cover);
        let shade = column(0);
        shade.add_css_class("artist-shade");
        let info = column(8);
        info.set_valign(Align::End);
        info.set_vexpand(true);
        info.append(&label("ARTISTA", "eyebrow"));
        info.append(&text(artist, "artist-name"));
        let tags = row(6);
        for genre in ["indie", "electrónica", "pop"] {
            tags.append(&label(genre, "genre"));
        }
        info.append(&tags);
        info.append(&label(
            &format!(
                "{} reproducciones en tu biblioteca",
                tracks.iter().map(|&id| model::PLAYS[id]).sum::<usize>()
            ),
            "listener-count",
        ));
        shade.append(&info);
        hero.add_overlay(&shade);
        page.append(&hero);
        page.append(&self.music_actions(tracks.clone(), artist, None));
        let top = column(12);
        top.append(&heading("Top canciones", 2));
        self.songs(&top, tracks.into_iter().take(6).collect());
        page.append(&top);
        self.discography(page, artist, None);
        let similar = column(12);
        similar.append(&heading("Artistas similares", 2));
        let cards = row(12);
        let limit = (self.layout.get().center - 2 * INSET) / 142;
        for (i, t) in TRACKS
            .iter()
            .take(8)
            .enumerate()
            .filter(|(_, t)| t.artist != artist)
            .take(limit as usize)
        {
            let card = column(8);
            let photo = self.cover(i, 104);
            photo.add_css_class("avatar");
            card.append(&photo);
            card.append(&text(t.artist, "entry-title"));
            let button = gtk::Button::builder()
                .child(&card)
                .css_classes(["music-card"])
                .width_request(130)
                .hexpand(false)
                .build();
            self.link(&button, View::Artist(t.artist));
            cards.append(&button);
        }
        similar.append(&cards);
        page.append(&similar);
    }

    fn discography(self: &Rc<Self>, page: &gtk::Box, artist: &'static str, exclude: Option<Album>) {
        let keys = albums(artist)
            .into_iter()
            .filter(|&key| Some(key) != exclude)
            .collect::<Vec<_>>();
        if keys.is_empty() {
            return;
        }
        let section = column(12);
        section.append(&heading(
            if exclude.is_none() {
                "Discografía"
            } else {
                "Otros álbumes del artista"
            },
            2,
        ));
        let grid = gtk::FlowBox::builder()
            .min_children_per_line(1)
            .max_children_per_line(8)
            .halign(Align::Start)
            .selection_mode(gtk::SelectionMode::None)
            .build();
        for key in keys {
            let tracks = album_tracks(key);
            let card = column(6);
            let image = self.cover(TRACKS[tracks[0]].art.unwrap_or(0), 156);
            card.append(&image);
            card.append(&text(key.1, "entry-title"));
            card.append(&text(
                &format!("{} canciones", tracks.len()),
                "entry-subtitle",
            ));
            let button = gtk::Button::builder()
                .child(&card)
                .css_classes(["music-card", "album-link"])
                .build();
            name(&button, &format!("Abrir álbum {}", key.1));
            self.link(&button, View::Album(key.0, key.1));
            grid.append(&button);
        }
        section.append(&grid);
        page.append(&section);
    }

    pub(super) fn album(self: &Rc<Self>, page: &gtk::Box, key: Album) {
        let tracks = album_tracks(key);
        page.set_spacing(32);
        page.add_css_class("album");
        page.append(&self.back_button());
        let Some(&first) = tracks.first() else {
            page.append(&label("Álbum sin canciones.", "secondary"));
            return;
        };
        let narrow = self.layout.get().center < 648;
        let hero = row(16);
        let cover = self.cover(
            TRACKS[first].art.unwrap_or(0),
            if narrow { 130 } else { 220 },
        );
        cover.add_css_class("album-cover");
        hero.append(&cover);
        let info = column(8);
        info.set_valign(Align::End);
        info.append(&label("ÁLBUM", "eyebrow"));
        info.append(&text(key.1, "album-name"));
        let line = row(8);
        let artist = gtk::Button::builder()
            .label(key.0)
            .css_classes(["artist-link"])
            .build();
        self.link(&artist, View::Artist(key.0));
        line.append(&artist);
        line.append(&text(&format!("· {} canciones", tracks.len()), "secondary"));
        info.append(&line);
        let actions = self.music_actions(tracks.clone(), key.0, Some(key.1));
        if !narrow {
            info.append(&actions);
        }
        hero.append(&info);
        page.append(&hero);
        if narrow {
            page.append(&actions);
        }
        self.songs(page, tracks);
        self.discography(page, key.0, Some(key));
    }
}
