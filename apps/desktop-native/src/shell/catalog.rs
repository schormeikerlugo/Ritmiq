//! Session-local catalog. IDs refer to the immutable demo tracks. Playlist IDs
//! are never recycled, including after deletion or a trip through history.
use super::model::{LISTS, PLAYS, TRACKS, fold};
use std::collections::{BTreeMap, HashSet};

pub const FAVORITES: usize = 0;
pub type Album = (&'static str, &'static str);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Playlists,
    Artists,
    Downloaded,
    Songs,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Recent,
    Name,
    Plays,
}

#[derive(Clone, Default)]
pub struct Browser {
    pub tab: Tab,
    pub sort: Sort,
    pub search_open: bool,
    pub query: String,
    pub selected: Option<HashSet<usize>>,
}

impl Browser {
    pub fn select_all(&mut self, visible: &[usize]) {
        let set = self.selected.get_or_insert_with(HashSet::new);
        if visible.iter().all(|id| set.contains(id)) {
            set.clear();
        } else {
            *set = visible.iter().copied().collect();
        }
    }
    pub fn selection(&self, visible: &[usize]) -> Vec<usize> {
        visible
            .iter()
            .copied()
            .filter(|id| self.selected.as_ref().is_some_and(|s| s.contains(id)))
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct Playlist {
    pub title: String,
    pub tracks: Vec<usize>,
    pub art: Option<usize>,
    album: Option<Album>,
}

pub struct Catalog {
    pub lists: BTreeMap<usize, Playlist>,
    order: Vec<usize>,
    pub downloaded: HashSet<usize>,
    pub library: HashSet<usize>,
    next_id: usize,
}

impl Default for Catalog {
    fn default() -> Self {
        let lists = LISTS
            .iter()
            .enumerate()
            .map(|(i, &(title, ids))| {
                (
                    i,
                    Playlist {
                        title: title.into(),
                        tracks: ids.to_vec(),
                        art: (1..=7).contains(&i).then_some(i + 9),
                        album: None,
                    },
                )
            })
            .collect();
        Self {
            lists,
            order: (0..LISTS.len()).collect(),
            next_id: LISTS.len(),
            library: (0..TRACKS.len()).collect(),
            downloaded: (0..TRACKS.len()).filter(|&i| TRACKS[i].saved).collect(),
        }
    }
}

impl Catalog {
    pub fn tracks(&self, id: usize) -> &[usize] {
        self.lists.get(&id).map_or(&[], |p| p.tracks.as_slice())
    }
    pub fn liked(&self, id: usize) -> bool {
        self.tracks(FAVORITES).contains(&id)
    }
    pub fn list_ids(&self) -> &[usize] {
        &self.order
    }
    pub fn move_list(&mut self, from: usize, to: usize) {
        if from == FAVORITES || to == FAVORITES {
            return;
        }
        let index = |id| self.order.iter().position(|&i| i == id);
        if let (Some(a), Some(b)) = (index(from), index(to)) {
            self.order.remove(a);
            self.order.insert(b, from);
        }
    }
    pub fn edit(
        &mut self,
        id: Option<usize>,
        title: &str,
        art: Option<usize>,
        tracks: &[usize],
    ) -> Result<usize, &'static str> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 80 {
            return Err("Escribe un nombre de 1 a 80 caracteres.");
        }
        if self
            .lists
            .iter()
            .any(|(&i, p)| Some(i) != id && fold(&p.title) == fold(title))
        {
            return Err("Ya existe una playlist con ese nombre.");
        }
        if let Some(id) = id {
            if id == FAVORITES {
                return Err("Favoritas está protegida.");
            }
            let list = self.lists.get_mut(&id).ok_or("La playlist ya no existe.")?;
            list.title = title.into();
            list.art = art;
            Ok(id)
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.lists.insert(
                id,
                Playlist {
                    title: title.into(),
                    art,
                    tracks: Vec::new(),
                    album: None,
                },
            );
            self.order.insert(1, id);
            self.add(id, tracks);
            Ok(id)
        }
    }
    pub fn delete(&mut self, id: usize) -> bool {
        if id == FAVORITES || self.lists.remove(&id).is_none() {
            return false;
        }
        self.order.retain(|&i| i != id);
        true
    }
    pub fn add(&mut self, id: usize, ids: &[usize]) {
        let Some(list) = self.lists.get_mut(&id) else {
            return;
        };
        let mut existing: HashSet<_> = list.tracks.iter().copied().collect();
        for &track in ids {
            if track < TRACKS.len() && existing.insert(track) {
                list.tracks.push(track);
                self.library.insert(track);
            }
        }
    }
    pub fn remove(&mut self, id: usize, ids: &[usize]) {
        if let Some(list) = self.lists.get_mut(&id) {
            list.tracks.retain(|i| !ids.contains(i));
        }
    }
    pub fn remove_library(&mut self, ids: &[usize]) {
        for id in ids {
            self.library.remove(id);
            self.downloaded.remove(id);
        }
        for list in self.lists.values_mut() {
            list.tracks.retain(|i| !ids.contains(i));
        }
    }
    pub fn toggle(&mut self, id: usize, tracks: &[usize]) {
        if tracks.iter().all(|i| self.tracks(id).contains(i)) {
            self.remove(id, tracks);
        } else {
            self.add(id, tracks);
        }
    }
    pub fn toggle_downloads(&mut self, ids: &[usize]) {
        if ids.iter().all(|id| self.downloaded.contains(id)) {
            self.downloaded.retain(|id| !ids.contains(id));
        } else {
            self.downloaded.extend(ids.iter().copied());
            self.library.extend(ids.iter().copied());
        }
    }
    pub fn reorder(&mut self, list: usize, from: usize, to: usize) {
        let Some(p) = self.lists.get_mut(&list) else {
            return;
        };
        let index = |id| p.tracks.iter().position(|&i| i == id);
        if let (Some(a), Some(b)) = (index(from), index(to)) {
            p.tracks.remove(a);
            p.tracks.insert(b, from);
        }
    }
    pub fn saved_album(&self, album: Album) -> Option<usize> {
        self.lists
            .iter()
            .find_map(|(&id, p)| (p.album == Some(album)).then_some(id))
    }
    pub fn save_album(&mut self, album: Album) -> usize {
        if let Some(id) = self.saved_album(album) {
            return id;
        }
        let tracks = album_tracks(album);
        let art = tracks.first().and_then(|&id| TRACKS[id].art);
        let base = format!("{} · {}", album.1, album.0);
        let mut name = base.clone();
        let mut n = 2;
        while self.lists.values().any(|p| fold(&p.title) == fold(&name)) {
            name = format!("{base} ({n})");
            n += 1;
        }
        let id = self
            .edit(None, &name, art, &tracks)
            .expect("Nombre válido del catálogo de muestra");
        self.lists.get_mut(&id).unwrap().album = Some(album);
        id
    }
    pub fn songs(&self, browse: &Browser) -> Vec<usize> {
        let mut ids = super::model::matches(&browse.query);
        ids.retain(|id| {
            self.library.contains(id)
                && (browse.tab != Tab::Downloaded || self.downloaded.contains(id))
        });
        match browse.sort {
            Sort::Recent => {}
            Sort::Name => ids.sort_by_cached_key(|&id| fold(TRACKS[id].title)),
            Sort::Plays => ids.sort_by_key(|&id| std::cmp::Reverse(PLAYS[id])),
        }
        ids
    }
    pub fn artists(&self, browse: &Browser) -> Vec<(usize, usize)> {
        let mut seen = HashSet::new();
        let query = fold(&browse.query);
        let mut output = Vec::new();
        for (i, t) in TRACKS.iter().enumerate() {
            if self.library.contains(&i) && seen.insert(t.artist) && fold(t.artist).contains(&query)
            {
                let plays = artist_tracks(t.artist)
                    .iter()
                    .map(|&id| PLAYS[id])
                    .sum::<usize>();
                output.push((i, plays));
            }
        }
        match browse.sort {
            Sort::Recent => {}
            Sort::Name => output.sort_by_cached_key(|&(i, _)| fold(TRACKS[i].artist)),
            Sort::Plays => output.sort_by_key(|&(_, n)| std::cmp::Reverse(n)),
        }
        output
    }
    pub fn playlists(&self, browse: &Browser) -> Vec<usize> {
        let mut ids = self.order.clone();
        let query = fold(&browse.query);
        ids.retain(|i| fold(&self.lists[i].title).contains(&query));
        match browse.sort {
            Sort::Recent => {}
            Sort::Name => ids.sort_by_cached_key(|i| fold(&self.lists[i].title)),
            Sort::Plays => ids.sort_by_key(|i| {
                std::cmp::Reverse(
                    self.lists[i]
                        .tracks
                        .iter()
                        .map(|&t| PLAYS[t])
                        .sum::<usize>(),
                )
            }),
        }
        ids
    }
}

pub fn artist_tracks(artist: &str) -> Vec<usize> {
    (0..TRACKS.len())
        .filter(|&id| TRACKS[id].artist == artist)
        .collect()
}
pub fn albums(artist: &'static str) -> Vec<Album> {
    let mut seen = HashSet::new();
    artist_tracks(artist)
        .into_iter()
        .filter_map(|id| {
            let album = TRACKS[id].album;
            seen.insert(album).then_some((artist, album))
        })
        .collect()
}
pub fn album_tracks((artist, album): Album) -> Vec<usize> {
    artist_tracks(artist)
        .into_iter()
        .filter(|&id| TRACKS[id].album == album)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_ids_and_protected_favorites() {
        let mut c = Catalog::default();
        c.move_list(1, 2);
        assert_eq!(&c.list_ids()[..3], &[0, 2, 1]);
        c.move_list(1, 0);
        c.move_list(0, 2);
        assert_eq!(&c.list_ids()[..3], &[0, 2, 1]);
        assert!(!c.delete(0));
        assert!(c.edit(Some(0), "Prueba", None, &[]).is_err());
        assert!(c.edit(None, "  RUTA NOCTURNA ", None, &[]).is_err());
        let id = c.edit(None, "Nueva", None, &[1, 2, 2]).unwrap();
        assert_eq!(c.tracks(id), [1, 2]);
        c.edit(Some(id), "Otra", Some(1), &[]).unwrap();
        assert_eq!(c.tracks(id), [1, 2]);
        assert!(c.delete(id));
        assert_ne!(id, c.edit(None, "Otra", None, &[]).unwrap());
        assert_eq!(c.list_ids()[0], 0);
    }
    #[test]
    fn filter_sort_and_selection() {
        let c = Catalog::default();
        let mut b = Browser {
            tab: Tab::Downloaded,
            ..Default::default()
        };
        assert_eq!(c.songs(&b).len(), 16);
        b.query = " ATLAS sur ".into();
        assert_eq!(c.songs(&b), [0, 24]);
        b.select_all(&c.songs(&b));
        b.sort = Sort::Name;
        assert_eq!(b.selection(&c.songs(&b)), [24, 0]);
        b.select_all(&c.songs(&b));
        assert!(b.selection(&c.songs(&b)).is_empty());
        assert!(super::super::model::matches("ultima senal").contains(&2));
    }
    #[test]
    fn collection_actions() {
        let mut c = Catalog::default();
        c.toggle(0, &[2, 20]);
        assert!(c.liked(2) && c.liked(20));
        c.toggle(0, &[2, 20]);
        assert!(!c.liked(2) && !c.liked(20));
        c.reorder(1, 0, 2);
        assert_eq!(&c.tracks(1)[..3], [1, 2, 0]);
        c.remove(1, &[3]);
        assert!(c.downloaded.contains(&3) && c.library.contains(&3));
        c.remove_library(&[3]);
        assert!(!c.downloaded.contains(&3) && c.lists.values().all(|p| !p.tracks.contains(&3)));
    }
    #[test]
    fn album_uses_artist_identity_and_never_duplicates() {
        let mut c = Catalog::default();
        let key = albums("Atlas Sur")[0];
        let id = c.save_album(key);
        assert_eq!(c.save_album(key), id);
        assert_eq!(c.tracks(id), [0, 8, 16, 24, 32, 40]);
        assert!(album_tracks(("Nara", "Meridiano")).is_empty());
        assert!(c.delete(id));
        assert_ne!(c.save_album(key), id);
    }
}
