//! Three-way playlist merge: native edits, previous server snapshot and fresh rows.
use super::{
    catalog::{Catalog, FAVORITES, Media, Playlist},
    store::Result,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub(super) fn valid_video(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Identity {
    pub id: Uuid,
    pub yt: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub metadata_edited: bool,
}

#[derive(Clone, Deserialize)]
pub(super) struct Song {
    pub id: Uuid,
    pub user_id: Uuid,
    pub yt_id: Option<String>,
    pub cover_url: Option<String>,
    #[serde(default)]
    pub metadata_edited: bool,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_seconds: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct List {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub is_favorites: bool,
    pub sort_key: i64,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub tracks: Vec<Uuid>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Baseline {
    pub tracks: BTreeMap<usize, Identity>,
    lists: BTreeMap<usize, List>,
    order: Vec<usize>,
}

pub(super) struct Snapshot {
    pub owner: Uuid,
    pub songs: Vec<Song>,
    pub lists: Vec<List>,
    pub files: HashMap<String, super::store::Existing>,
}

#[derive(Default)]
pub(super) struct Replica {
    rev: Option<i64>,
    songs: Vec<Song>,
    lists: Vec<List>,
    pub legacy: bool,
}

#[derive(Deserialize)]
pub(super) struct Delta {
    owner: Uuid,
    rev: i64,
    reset: bool,
    replace: HashSet<Uuid>,
    relists: HashSet<Uuid>,
    songs: Vec<Song>,
    lists: Vec<List>,
    ordering: Option<Vec<Uuid>>,
}

impl Replica {
    pub fn cursor(&self) -> i64 {
        self.rev.unwrap_or(-1)
    }
    pub fn apply(&mut self, owner: Uuid, delta: Delta) -> Result<Snapshot> {
        let invalid = "Revisión de biblioteca no válida.";
        if delta.owner != owner
            || delta.rev < 0
            || (!delta.reset && (self.rev.is_none() || delta.rev < self.cursor()))
        {
            return Err(invalid.into());
        }
        let (mut songs, mut lists) = if delta.reset {
            (vec![], vec![])
        } else {
            (self.songs.clone(), self.lists.clone())
        };
        songs.retain(|s| !delta.replace.contains(&s.id));
        lists.retain(|l| !delta.relists.contains(&l.id));
        songs.extend(delta.songs);
        lists.extend(delta.lists);
        if let Some(order) = delta.ordering {
            let indices: HashMap<_, _> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
            if indices.len() != lists.len() || lists.iter().any(|l| !indices.contains_key(&l.id)) {
                return Err(invalid.into());
            }
            lists.sort_by_key(|l| indices[&l.id]);
        }
        let ids: HashSet<_> = songs.iter().map(|s| s.id).collect();
        if ids.len() != songs.len()
            || songs.iter().any(|s| s.user_id != owner)
            || lists
                .iter()
                .any(|l| l.user_id != owner || l.tracks.iter().any(|id| !ids.contains(id)))
        {
            return Err(invalid.into());
        }
        self.rev = Some(delta.rev);
        self.songs = songs.clone();
        self.lists = lists.clone();
        Ok(Snapshot {
            owner,
            songs,
            lists,
            files: Default::default(),
        })
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Change {
    index: usize,
    pub before: Option<List>,
    pub after: Option<List>,
}

impl Catalog {
    pub fn remote_list(&self, index: usize) -> Option<Uuid> {
        self.cloud
            .lists
            .get(&index)
            .filter(|l| !l.is_favorites)
            .map(|l| l.id)
    }
    pub fn playlist_cover(&self, index: usize) -> Option<&str> {
        self.cloud.lists.get(&index)?.cover_url.as_deref()
    }
    // Advance only the versions we actually sent and read back. The live
    // playlist may already have been edited or deleted during the request.
    pub fn acknowledge(&mut self, sent: &[Change], fresh: &Snapshot) -> Result<()> {
        for change in sent {
            let list = change.after.as_ref().or(change.before.as_ref()).unwrap();
            if list.user_id != fresh.owner
                || fresh.lists.iter().find(|l| l.id == list.id) != change.after.as_ref()
            {
                return Err(
                    "La nube no confirmó todos los cambios. Actualiza y revisa las playlists."
                        .into(),
                );
            }
        }
        for change in sent {
            if let Some(after) = &change.after {
                self.cloud.lists.insert(change.index, after.clone());
            } else {
                self.cloud.lists.remove(&change.index);
            }
        }
        let indices: HashMap<_, _> = self.cloud.lists.iter().map(|(&i, l)| (l.id, i)).collect();
        self.cloud.order = fresh
            .lists
            .iter()
            .filter_map(|l| indices.get(&l.id).copied())
            .collect();
        Ok(())
    }

    fn remote_ids(&self, list: &Playlist) -> Vec<Uuid> {
        list.tracks
            .iter()
            .filter_map(|i| self.cloud.tracks.get(i).map(|t| t.id))
            .collect()
    }
    fn changed_list(&self, index: usize) -> bool {
        let Some(old) = self.cloud.lists.get(&index) else {
            return false;
        };
        self.lists
            .get(&index)
            .is_none_or(|list| list.title != old.name || self.remote_ids(list) != old.tracks)
    }
    fn reordered(&self) -> bool {
        let before: Vec<_> = self
            .cloud
            .order
            .iter()
            .filter(|i| self.lists.contains_key(i))
            .collect();
        let after: Vec<_> = self
            .order
            .iter()
            .filter(|i| self.cloud.lists.contains_key(i))
            .collect();
        before != after
    }

    /// Retain the indices held by the player. Never take a file path from HTTP.
    pub fn merge(&mut self, snapshot: Snapshot, discard: bool) -> Result<usize> {
        self.index = Default::default();
        let Snapshot {
            owner,
            songs,
            lists,
            mut files,
        } = snapshot;
        if songs.iter().any(|t| t.user_id != owner)
            || lists.iter().any(|l| l.user_id != owner)
            || lists.iter().filter(|l| l.is_favorites).count() > 1
        {
            return Err("La biblioteca no corresponde a esta cuenta.".into());
        }
        let mut ids = HashSet::new();
        let mut videos = HashSet::new();
        for song in &songs {
            if !ids.insert(song.id) || song.yt_id.as_ref().is_some_and(|yt| !videos.insert(yt)) {
                return Err(
                    "Respuesta de canciones duplicada. Reintenta la sincronización.".into(),
                );
            }
        }
        if lists
            .iter()
            .flat_map(|l| &l.tracks)
            .any(|id| !ids.contains(id))
        {
            return Err("La biblioteca cambió durante la lectura. Vuelve a sincronizar.".into());
        }
        let dirty: HashSet<_> = self
            .cloud
            .lists
            .keys()
            .copied()
            .filter(|&i| !discard && self.changed_list(i))
            .collect();
        let manual = self.reordered() && !discard;
        let by_id: HashMap<_, _> = self.cloud.tracks.iter().map(|(&i, t)| (t.id, i)).collect();
        let by_yt: HashMap<_, _> = self
            .cloud
            .tracks
            .iter()
            .filter_map(|(&i, t)| Some((t.yt.clone()?, i)))
            .collect();
        let mut lookup = HashMap::new();
        for t in songs {
            let mut path = t
                .yt_id
                .as_ref()
                .and_then(|yt| files.remove(yt))
                .map(|f| f.path);
            let existing = by_id
                .get(&t.id)
                .copied()
                .or_else(|| t.yt_id.as_ref().and_then(|yt| by_yt.get(yt).copied()))
                .or_else(|| {
                    path.as_ref()
                        .and_then(|p| self.media.iter().position(|m| m.path.as_ref() == Some(p)))
                });
            let i = existing.unwrap_or(self.media.len());
            if let Some(old) = self.cloud.tracks.get(&i) {
                if old.yt == t.yt_id && self.media[i].path.as_ref().is_some_and(|p| p.is_file()) {
                    path = self.media[i].path.clone();
                }
                if old.id != t.id {
                    for list in self.cloud.lists.values_mut() {
                        for item in &mut list.tracks {
                            if *item == old.id {
                                *item = t.id;
                            }
                        }
                    }
                }
            }
            if path.is_some() {
                self.downloaded.insert(i);
            } else {
                self.downloaded.remove(&i);
            }
            let item = Media {
                title: t.title,
                artist: t.artist.unwrap_or_else(|| "Artista desconocido".into()),
                album: t.album.unwrap_or_else(|| "Sin álbum".into()),
                seconds: t.duration_seconds.unwrap_or_default().round() as u64,
                path,
                art: None,
                plays: self.media.get(i).map_or(0, |t| t.plays),
            };
            if i == self.media.len() {
                self.media.push(item);
            } else {
                self.media[i] = item;
            }
            if existing.is_none() {
                self.library.insert(i);
            }
            self.cloud.tracks.insert(
                i,
                Identity {
                    id: t.id,
                    yt: t.yt_id,
                    cover_url: t.cover_url,
                    metadata_edited: t.metadata_edited,
                },
            );
            lookup.insert(t.id, i);
        }
        // An older Electron download can predate the current server snapshot.
        // Keep it local, without inventing a cloud identity or uploading it.
        for file in files.into_values() {
            let existing = self
                .media
                .iter()
                .position(|m| m.path.as_ref() == Some(&file.path));
            let i = existing.unwrap_or(self.media.len());
            if existing.is_none() {
                self.media.push(Media {
                    title: file.title,
                    artist: file.artist,
                    album: file.album,
                    art: None,
                    path: Some(file.path),
                    seconds: file.seconds,
                    plays: 0,
                });
                self.library.insert(i);
            }
            if self.library.contains(&i) {
                self.downloaded.insert(i);
            }
        }
        for (&idx, t) in &self.cloud.tracks {
            if !lookup.contains_key(&t.id) && !self.downloaded.contains(&idx) {
                self.library.remove(&idx);
            }
        }
        let prev: HashMap<_, _> = self.cloud.lists.iter().map(|(&i, l)| (l.id, i)).collect();
        let mut order = vec![];
        let mut conflicts = 0;
        for mut remote in lists {
            let i = if remote.is_favorites {
                FAVORITES
            } else if let Some(&id) = prev.get(&remote.id) {
                id
            } else if let Some((&id, _)) = self.lists.iter().find(|(_, l)| l.key == remote.id) {
                id
            } else {
                let id = self.next_id;
                self.next_id += 1;
                id
            };
            order.push(i);
            if dirty.contains(&i) && self.cloud.lists.get(&i) != Some(&remote) {
                let already_applied = self
                    .lists
                    .get(&i)
                    .is_some_and(|l| l.title == remote.name && self.remote_ids(l) == remote.tracks);
                if !already_applied {
                    conflicts += 1;
                    continue;
                }
            }
            if !dirty.contains(&i) {
                let keep_order = self
                    .lists
                    .get(&i)
                    .is_some_and(|l| self.remote_ids(l) == remote.tracks);
                let mut tracks: Vec<_> = remote
                    .tracks
                    .iter()
                    .filter_map(|id| lookup.get(id).copied())
                    .collect();
                let list = self.lists.entry(i).or_insert_with(|| Playlist {
                    title: String::new(),
                    art: None,
                    tracks: vec![],
                    album: None,
                    key: remote.id,
                });
                tracks.extend(
                    list.tracks
                        .iter()
                        .filter(|id| !self.cloud.tracks.contains_key(id))
                        .copied(),
                );
                list.key = remote.id;
                list.title = remote.name.clone();
                if !keep_order {
                    list.tracks = tracks;
                }
            }
            if manual && let Some(old) = self.cloud.lists.get(&i) {
                remote.sort_key = old.sort_key;
            }
            self.cloud.lists.insert(i, remote);
        }
        let missing: Vec<_> = self
            .cloud
            .lists
            .keys()
            .copied()
            .filter(|i| !order.contains(i))
            .collect();
        for i in missing {
            if dirty.contains(&i) && self.lists.contains_key(&i) {
                conflicts += 1;
                continue;
            }
            self.cloud.lists.remove(&i);
            if i != FAVORITES
                && self
                    .lists
                    .get(&i)
                    .is_some_and(|l| l.tracks.iter().all(|t| self.cloud.tracks.contains_key(t)))
            {
                self.delete(i);
            }
        }
        if !manual {
            self.cloud.order = order.clone();
        }
        let mut combined = vec![FAVORITES];
        if !manual {
            combined.extend(
                self.order
                    .iter()
                    .copied()
                    .filter(|&i| i != FAVORITES && !self.cloud.lists.contains_key(&i)),
            );
        }
        let original = self.order.clone();
        let (first, second) = if manual {
            (&original, &order)
        } else {
            (&order, &original)
        };
        for &i in first.iter().chain(second) {
            if self.lists.contains_key(&i) && !combined.contains(&i) {
                combined.push(i);
            }
        }
        self.order = combined;
        Ok(conflicts)
    }

    pub fn changes(&self, owner: Uuid) -> Vec<Change> {
        let mut changes = Vec::new();
        let reorder = self.reordered();
        let max = self
            .cloud
            .lists
            .values()
            .map(|l| l.sort_key)
            .max()
            .unwrap_or_default();
        for (pos, &i) in self.order.iter().enumerate() {
            let list = &self.lists[&i];
            let before = self.cloud.lists.get(&i).cloned();
            let tracks = self.remote_ids(list);
            if before.is_none() && tracks.is_empty() {
                continue;
            }
            let sort_key = match &before {
                Some(list) if !reorder => list.sort_key,
                _ => max.saturating_add((self.order.len() - pos) as i64),
            };
            let after = List {
                cover_url: before.as_ref().and_then(|l| l.cover_url.clone()),
                id: list.key,
                user_id: owner,
                name: list.title.clone(),
                is_favorites: i == FAVORITES,
                sort_key,
                tracks,
            };
            if before.as_ref() != Some(&after) {
                changes.push(Change {
                    index: i,
                    before,
                    after: Some(after),
                });
            }
        }
        for (&i, list) in &self.cloud.lists {
            if i != FAVORITES && !self.lists.contains_key(&i) {
                changes.push(Change {
                    index: i,
                    before: Some(list.clone()),
                    after: None,
                });
            }
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incremental_snapshot_removes_deleted_rows_and_rejects_foreign_data() {
        let owner = Uuid::new_v4();
        let id = Uuid::new_v4();
        let mut replica = Replica::default();
        let mut data = serde_json::json!({"owner":owner,"rev":3,"reset":true,
          "replace":[],"relists":[],"songs":[{"id":id,"user_id":owner,"title":"demo"}],"lists":[]});
        let read = |data: &serde_json::Value| serde_json::from_value(data.clone()).unwrap();
        assert_eq!(replica.apply(owner, read(&data)).unwrap().songs.len(), 1);
        assert!(replica.apply(Uuid::new_v4(), read(&data)).is_err());
        data["reset"] = false.into();
        data["rev"] = 4.into();
        data["replace"] = serde_json::json!([id]);
        data["songs"] = serde_json::json!([]);
        assert!(replica.apply(owner, read(&data)).unwrap().songs.is_empty());
        data["rev"] = 2.into();
        assert!(replica.apply(owner, read(&data)).is_err());
        assert_eq!(replica.cursor(), 4);
    }
    fn snapshot(owner: Uuid, track: Uuid, list: Uuid) -> Snapshot {
        Snapshot {
            owner,
            songs: vec![Song {
                cover_url: None,
                metadata_edited: false,
                id: track,
                user_id: owner,
                yt_id: Some("demo0000000".into()),
                title: "Uno".into(),
                artist: None,
                album: None,
                duration_seconds: Some(3.),
            }],
            lists: vec![List {
                cover_url: None,
                id: list,
                user_id: owner,
                name: "Ruta".into(),
                is_favorites: false,
                sort_key: 1,
                tracks: vec![track],
            }],
            files: HashMap::new(),
        }
    }
    #[test]
    fn edits_while_publishing_new_playlist_survive_readback() {
        let (owner, id, list) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut c = Catalog::local();
        c.merge(snapshot(owner, id, list), false).unwrap();
        let new = c.edit(None, "Viaje", None, &[0]).unwrap();
        c.merge(snapshot(owner, id, list), false).unwrap();
        assert_eq!(c.order, [FAVORITES, new, 1]);
        let sent = c.changes(owner);
        c.edit(Some(new), "Viaje actualizado", None, &[]).unwrap();
        let mut fresh = snapshot(owner, id, list);
        assert!(c.acknowledge(&sent, &fresh).is_err());
        fresh.lists.insert(0, sent[0].after.clone().unwrap());
        c.acknowledge(&sent, &fresh).unwrap();
        assert_eq!(c.merge(fresh, false).unwrap(), 0);
        assert_eq!(c.lists[&new].title, "Viaje actualizado");
        let pending = c.changes(owner);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].before.as_ref().unwrap().name, "Viaje");
    }
    #[test]
    fn merge_preserves_audio_and_id_drift() {
        let (owner, id, list) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut c = Catalog::local();
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut first = snapshot(owner, id, list);
        first.files.insert(
            "demo0000000".into(),
            super::super::store::Existing {
                path: file.path().into(),
                title: "Local".into(),
                artist: String::new(),
                album: String::new(),
                seconds: 3,
            },
        );
        c.merge(first, false).unwrap();
        let mut second = snapshot(owner, Uuid::new_v4(), list);
        second.songs[0].title = "Corregido".into();
        c.merge(second, false).unwrap();
        assert_eq!(c.media.len(), 1);
        assert_eq!(c.media[0].title, "Corregido");
        assert_eq!(c.media[0].path.as_deref(), Some(file.path()));
        assert!(c.changes(owner).is_empty());
        assert_eq!(c.tracks(1), [0]);
    }
    #[test]
    fn conflicts_and_other_accounts_preserve_local_edits() {
        let (owner, id, list) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut c = Catalog::local();
        c.merge(snapshot(owner, id, list), false).unwrap();
        c.edit(Some(1), "Local", None, &[]).unwrap();
        let mut fresh = snapshot(owner, id, list);
        fresh.lists[0].name = "Remoto".into();
        assert_eq!(c.merge(fresh, false).unwrap(), 1);
        assert_eq!(c.lists[&1].title, "Local");
        assert_eq!(c.changes(owner).len(), 1);
        let mut wrong = snapshot(owner, id, list);
        wrong.songs[0].user_id = Uuid::new_v4();
        assert!(c.merge(wrong, false).is_err());
        c.merge(snapshot(owner, id, list), true).unwrap();
        assert!(c.changes(owner).is_empty());
    }
}
