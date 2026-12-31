//! Session-local catalog. IDs refer to stable positions in `media`. Playlist IDs
//! are never recycled, including after deletion or a trip through history.
use super::model::{LISTS, PLAYS, TRACKS, fold};
use crate::audio::FileTrack;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

pub const FAVORITES: usize = 0;
pub type Album = (String, String);

#[derive(Clone, Serialize, Deserialize)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: Option<usize>,
    pub seconds: u64,
    pub plays: usize,
    pub path: Option<PathBuf>,
}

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
    pub page: usize,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub key: uuid::Uuid,
    pub title: String,
    pub tracks: Vec<usize>,
    pub art: Option<usize>,
    pub(super) album: Option<Album>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub media: Vec<Media>,
    pub lists: BTreeMap<usize, Playlist>,
    pub(super) order: Vec<usize>,
    pub downloaded: HashSet<usize>,
    pub library: HashSet<usize>,
    pub(super) next_id: usize,
    #[serde(default)]
    pub(super) cloud: super::sync::Baseline,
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
                        key: uuid::Uuid::new_v4(),
                        title: title.into(),
                        tracks: ids.to_vec(),
                        art: (1..=7).contains(&i).then_some(i + 9),
                        album: None,
                    },
                )
            })
            .collect();
        Self {
            cloud: Default::default(),
            media: TRACKS
                .iter()
                .enumerate()
                .map(|(i, t)| Media {
                    title: t.title.into(),
                    artist: t.artist.into(),
                    album: t.album.into(),
                    seconds: t.seconds as u64,
                    art: t.art,
                    plays: PLAYS[i],
                    path: None,
                })
                .collect(),
            lists,
            order: (0..LISTS.len()).collect(),
            next_id: LISTS.len(),
            library: (0..TRACKS.len()).collect(),
            downloaded: (0..TRACKS.len()).filter(|&i| TRACKS[i].saved).collect(),
        }
    }
}

impl Catalog {
    pub fn local() -> Self {
        let favorites = Playlist {
            key: uuid::Uuid::new_v4(),
            title: "Favoritas".into(),
            tracks: vec![],
            art: None,
            album: None,
        };
        Self {
            cloud: Default::default(),
            media: vec![],
            lists: BTreeMap::from([(FAVORITES, favorites)]),
            order: vec![FAVORITES],
            next_id: 1,
            downloaded: HashSet::new(),
            library: HashSet::new(),
        }
    }

    pub fn import(&mut self, track: FileTrack) -> usize {
        let id = self
            .media
            .iter()
            .position(|t| t.path.as_ref() == Some(&track.path))
            .unwrap_or_else(|| {
                self.media.push(Media {
                    title: track.title,
                    artist: track.artist,
                    album: track.album,
                    art: None,
                    seconds: (track.duration_ms + 500) / 1000,
                    plays: 0,
                    path: Some(track.path),
                });
                self.media.len() - 1
            });
        self.library.insert(id);
        id
    }

    pub fn matches(&self, query: &str) -> Vec<usize> {
        let query = fold(query);
        self.media
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                ((t.path.is_none() && !self.cloud.tracks.contains_key(i))
                    || self.library.contains(i))
                    && (query.is_empty()
                        || [&t.title, &t.artist, &t.album]
                            .iter()
                            .any(|field| fold(field).contains(&query)))
            })
            .map(|(id, _)| id)
            .collect()
    }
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
                    key: uuid::Uuid::new_v4(),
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
            if track < self.media.len() && existing.insert(track) {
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
    pub fn saved_album(&self, album: &Album) -> Option<usize> {
        self.lists
            .iter()
            .find_map(|(&id, p)| (p.album.as_ref() == Some(album)).then_some(id))
    }
    pub fn save_album(&mut self, album: Album) -> usize {
        if let Some(id) = self.saved_album(&album) {
            return id;
        }
        let tracks = self.album_tracks(&album);
        let art = tracks.first().and_then(|&id| self.media[id].art);
        let base: String = format!("{} · {}", album.1, album.0)
            .chars()
            .take(64)
            .collect();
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
        let mut ids = self.matches(&browse.query);
        ids.retain(|id| {
            self.library.contains(id)
                && (browse.tab != Tab::Downloaded || self.downloaded.contains(id))
        });
        match browse.sort {
            Sort::Recent => {}
            Sort::Name => ids.sort_by_cached_key(|&id| fold(&self.media[id].title)),
            Sort::Plays => ids.sort_by_key(|&id| std::cmp::Reverse(self.media[id].plays)),
        }
        ids
    }
    pub fn artists(&self, browse: &Browser) -> Vec<(usize, usize)> {
        let mut seen = HashSet::new();
        let query = fold(&browse.query);
        let mut output = Vec::new();
        let mut totals: HashMap<&str, usize> = HashMap::new();
        for (i, t) in self.media.iter().enumerate() {
            if self.library.contains(&i)
                || (t.path.is_none() && !self.cloud.tracks.contains_key(&i))
            {
                *totals.entry(&t.artist).or_default() += t.plays;
            }
            if self.library.contains(&i)
                && seen.insert(&t.artist)
                && (query.is_empty() || fold(&t.artist).contains(&query))
            {
                output.push((i, 0));
            }
        }
        for (i, n) in &mut output {
            *n = totals[self.media[*i].artist.as_str()];
        }
        match browse.sort {
            Sort::Recent => {}
            Sort::Name => output.sort_by_cached_key(|&(i, _)| fold(&self.media[i].artist)),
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
                        .map(|&t| self.media[t].plays)
                        .sum::<usize>(),
                )
            }),
        }
        ids
    }
    pub fn artist_tracks(&self, artist: &str) -> Vec<usize> {
        (0..self.media.len())
            .filter(|id| {
                self.media[*id].artist == artist
                    && (self.library.contains(id)
                        || (self.media[*id].path.is_none() && !self.cloud.tracks.contains_key(id)))
            })
            .collect()
    }
    pub fn albums(&self, artist: &str) -> Vec<Album> {
        let mut seen = HashSet::new();
        self.artist_tracks(artist)
            .into_iter()
            .filter_map(|id| {
                let album = &self.media[id].album;
                seen.insert(album)
                    .then(|| (artist.to_owned(), album.clone()))
            })
            .collect()
    }
    pub fn album_tracks(&self, (artist, album): &Album) -> Vec<usize> {
        self.artist_tracks(artist)
            .into_iter()
            .filter(|&id| &self.media[id].album == album)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opened_files_are_independent_from_demo_ids() {
        let mut c = Catalog::local();
        assert!(c.media.is_empty() && c.library.is_empty());
        let song = |i: usize| FileTrack {
            path: PathBuf::from(format!("/fixture/{i}.flac")),
            title: format!("Audio {i}"),
            artist: "Ada".into(),
            album: "Viaje".into(),
            duration_ms: 4_021,
        };
        for i in 0..64 {
            assert_eq!(c.import(song(i)), i);
        }
        c.remove_library(&[63]);
        assert!(c.matches("Audio 63").is_empty());
        assert_eq!(c.import(song(63)), 63);
        assert_eq!(c.media.len(), 64);
        assert_eq!(c.media[63].seconds, 4);
        assert_eq!(c.matches("Audio 63"), [63]);
        let id = c.save_album(("Ada".into(), "Viaje".into()));
        assert_eq!(c.tracks(id).len(), 64);
    }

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
        let key = c.albums("Atlas Sur").remove(0);
        let id = c.save_album(key.clone());
        assert_eq!(c.save_album(key.clone()), id);
        assert_eq!(c.tracks(id), [0, 8, 16, 24, 32, 40]);
        assert!(
            c.album_tracks(&("Nara".into(), "Meridiano".into()))
                .is_empty()
        );
        assert!(c.delete(id));
        assert_ne!(c.save_album(key), id);
    }
}
