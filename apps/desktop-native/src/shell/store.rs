//! Native checkpoints and the read-only compatibility boundary with Electron.
use super::catalog::{Catalog, FAVORITES};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    collections::HashMap,
    fs,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

pub(super) type Result<T> = std::result::Result<T, String>;
pub(super) const LOCAL: &str = "local";
const DB_ERROR: &str = "No se pudo acceder a la biblioteca nativa.";

pub(super) struct Store {
    db: Connection,
    pub dir: PathBuf,
    revision: i64,
}

pub(super) fn private_dir(path: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|_| DB_ERROR.to_owned())
}

impl Store {
    pub fn preference(&self, key: &str) -> Option<String> {
        self.db
            .query_row("SELECT value FROM preferences WHERE key=?", [key], |r| {
                r.get(0)
            })
            .ok()
    }
    pub fn set_preference(&self, key: &str, value: &str) -> Result<()> {
        self.db
            .execute(
                "INSERT OR REPLACE INTO preferences(key,value) VALUES(?,?)",
                params![key, value],
            )
            .map(|_| ())
            .map_err(|_| DB_ERROR.into())
    }
    pub fn appearance(&self) -> Option<(String, bool, i32, i32)> {
        let data: String = self
            .db
            .query_row(
                "SELECT value FROM preferences WHERE key='desktop'",
                [],
                |row| row.get(0),
            )
            .ok()?;
        serde_json::from_str(&data).ok()
    }
    pub fn save_appearance(
        &self,
        theme: &str,
        reduced: bool,
        volume: i32,
        unmuted: i32,
    ) -> Result<()> {
        let data = serde_json::json!([theme, reduced, volume, unmuted]).to_string();
        self.db
            .execute(
                "INSERT OR REPLACE INTO preferences VALUES('desktop',?)",
                [data],
            )
            .map_err(|_| DB_ERROR)?;
        Ok(())
    }
    pub fn open(dir: PathBuf) -> Result<Self> {
        private_dir(&dir)?;
        let file = dir.join("library.sqlite3");
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&file)
            .map_err(|_| DB_ERROR)?;
        let db = Connection::open(file).map_err(|_| DB_ERROR)?;
        db.busy_timeout(Duration::from_secs(2))
            .map_err(|_| DB_ERROR)?;
        db.execute_batch("PRAGMA journal_mode=WAL;
          PRAGMA trusted_schema=OFF;
          CREATE TABLE IF NOT EXISTS profiles(
            owner TEXT PRIMARY KEY, version INTEGER NOT NULL, snapshot TEXT NOT NULL CHECK(json_valid(snapshot))
          );
          CREATE TABLE IF NOT EXISTS preferences(key TEXT PRIMARY KEY,value TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS search_cache(
            owner TEXT NOT NULL,query TEXT NOT NULL,payload TEXT NOT NULL,
            saved INTEGER NOT NULL DEFAULT(unixepoch()),PRIMARY KEY(owner,query)
          );
          CREATE TABLE IF NOT EXISTS pending_plays(
            owner TEXT NOT NULL,id TEXT NOT NULL,event TEXT NOT NULL CHECK(json_valid(event)),
            PRIMARY KEY(owner,id)
          );
          CREATE TABLE IF NOT EXISTS deliveries(
            owner TEXT NOT NULL,track TEXT NOT NULL,receipt TEXT NOT NULL,PRIMARY KEY(owner,track)
          );
          CREATE TABLE IF NOT EXISTS download_issues(
            owner TEXT NOT NULL,track TEXT NOT NULL,video TEXT NOT NULL,reason TEXT NOT NULL,
            PRIMARY KEY(owner,track)
          );").map_err(|_|DB_ERROR)?;
        Ok(Self {
            db,
            dir,
            revision: 0,
        })
    }

    pub fn download_issue(
        &self,
        owner: Uuid,
        track: Uuid,
        video: &str,
        reason: Option<&str>,
    ) -> Result<()> {
        let account = owner.to_string();
        let track = track.to_string();
        if let Some(reason) = reason {
            self.db.execute(
                "INSERT OR REPLACE INTO download_issues(owner,track,video,reason) VALUES(?,?,?,?)",
                params![account, track, video, reason],
            )
        } else {
            self.db.execute(
                "DELETE FROM download_issues WHERE owner=? AND track=? AND video=?",
                params![account, track, video],
            )
        }
        .map(|_| ())
        .map_err(|_| DB_ERROR.into())
    }

    pub fn download_issues(&self, owner: Uuid) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self
            .db
            .prepare("SELECT track,video,reason FROM download_issues WHERE owner=? ORDER BY rowid")
            .map_err(|_| DB_ERROR)?;
        stmt.query_map([owner.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(|_| DB_ERROR)?
        .collect::<rusqlite::Result<_>>()
        .map_err(|_| DB_ERROR.into())
    }

    pub fn read_search(&self, owner: &str, q: &str) -> Option<String> {
        self.db.query_row("SELECT payload FROM search_cache WHERE owner=? AND query=? AND saved BETWEEN unixepoch()-? AND unixepoch()",params![owner,q,if q.starts_with("release-"){30*86400}else{86400}],|r|r.get(0)).ok()
    }
    pub fn save_search(&self, owner: &str, q: &str, data: &str) -> Result<()> {
        if data.len() > 512 * 1024 {
            return Ok(());
        }
        self.db
            .execute(
                "INSERT OR REPLACE INTO search_cache(owner,query,payload) VALUES(?,?,?)",
                params![owner, q, data],
            )
            .map_err(|_| DB_ERROR)?;
        self.db.execute("DELETE FROM search_cache WHERE owner=?1 AND (saved<unixepoch()-CASE WHEN query LIKE 'release-%' THEN 2592000 ELSE 86400 END OR rowid NOT IN
            (SELECT rowid FROM search_cache WHERE owner=?1 ORDER BY saved DESC,rowid DESC LIMIT 96))",[owner]).map_err(|_|DB_ERROR)?;
        Ok(())
    }
    pub fn clear_search(&self, owner: &str) {
        let _ = self
            .db
            .execute("DELETE FROM search_cache WHERE owner=?", [owner]);
    }
    pub fn search_bytes(&self, owner: &str) -> i64 {
        self.db.query_row("SELECT coalesce(sum(length(cast(payload as blob))),0) FROM search_cache WHERE owner=?",[owner],|r|r.get(0)).unwrap_or_default()
    }
    pub fn queue_play(&self, owner: Uuid, event: &serde_json::Value) -> Result<()> {
        let id = event["id"].as_str().ok_or(DB_ERROR)?;
        if event["user_id"] != owner.to_string() {
            return Err(DB_ERROR.into());
        }
        self.db
            .execute(
                "INSERT OR REPLACE INTO pending_plays(owner,id,event) VALUES(?,?,?)",
                params![owner.to_string(), id, event.to_string()],
            )
            .map_err(|_| DB_ERROR)?;
        Ok(())
    }

    pub fn pending_plays(&self, owner: Uuid) -> Result<Vec<serde_json::Value>> {
        let mut stmt = self
            .db
            .prepare("SELECT event FROM pending_plays WHERE owner=? ORDER BY rowid LIMIT 50")
            .map_err(|_| DB_ERROR)?;
        let rows = stmt
            .query_map([owner.to_string()], |r| r.get::<_, String>(0))
            .map_err(|_| DB_ERROR)?;
        rows.map(|r| serde_json::from_str(&r.map_err(|_| DB_ERROR)?).map_err(|_| DB_ERROR.into()))
            .collect()
    }

    pub fn acknowledge_plays(&mut self, owner: Uuid, rows: &[serde_json::Value]) -> Result<()> {
        let tx = self.db.transaction().map_err(|_| DB_ERROR)?;
        for row in rows {
            tx.execute(
                "DELETE FROM pending_plays WHERE owner=? AND id=? AND event=?",
                params![owner.to_string(), row["id"].as_str(), row.to_string()],
            )
            .map_err(|_| DB_ERROR)?;
        }
        tx.commit().map_err(|_| DB_ERROR.into())
    }

    pub fn load(&mut self, owner: &str) -> Result<Catalog> {
        let row: Option<(i64, String)> = self
            .db
            .query_row(
                "SELECT version,snapshot FROM profiles WHERE owner=?",
                [owner],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| DB_ERROR)?;
        let Some((revision, json)) = row else {
            self.revision = 0;
            return Ok(Catalog::local());
        };
        let mut c: Catalog =
            serde_json::from_str(&json).map_err(|_| "La biblioteca guardada no es compatible.")?;
        if !c.lists.contains_key(&FAVORITES)
            || c.order.first() != Some(&FAVORITES)
            || c.order.iter().any(|id| !c.lists.contains_key(id))
            || c.lists
                .values()
                .flat_map(|l| &l.tracks)
                .chain(&c.library)
                .chain(c.cloud.tracks.keys())
                .any(|&id| id >= c.media.len())
        {
            return Err("La biblioteca guardada contiene referencias inválidas.".into());
        }
        c.downloaded.retain(|&id| {
            c.media
                .get(id)
                .and_then(|t| t.path.as_ref())
                .is_some_and(|p| p.is_file())
        });
        for &id in c.cloud.tracks.keys() {
            if !c.downloaded.contains(&id) {
                c.media[id].path = None;
            }
        }
        self.revision = revision;
        Ok(c)
    }

    // Audio paths are references only. The profile, its remote baseline and a
    // pending delivery receipt must advance atomically, even across a crash.
    pub fn save(
        &mut self,
        owner: &str,
        catalog: &Catalog,
        delivery: Option<(Uuid, Uuid)>,
    ) -> Result<()> {
        let json =
            serde_json::to_string(catalog).map_err(|_| "No se pudo serializar la biblioteca.")?;
        let tx = self.db.transaction().map_err(|_| DB_ERROR)?;
        let changes = tx
            .execute(
                "INSERT INTO profiles(owner,version,snapshot) VALUES(?1,1,?2)
            ON CONFLICT(owner) DO UPDATE SET snapshot=excluded.snapshot,version=profiles.version+1
            WHERE profiles.version=?3",
                params![owner, json, self.revision],
            )
            .map_err(|_| DB_ERROR)?;
        if changes != 1 {
            return Err(
                "Otra ventana modificó esta biblioteca. Vuelve a abrir la aplicación.".into(),
            );
        }
        if let Some((id, receipt)) = delivery {
            tx.execute(
                "INSERT OR REPLACE INTO deliveries VALUES(?,?,?)",
                params![owner, id.to_string(), receipt.to_string()],
            )
            .map_err(|_| DB_ERROR)?;
        }
        tx.commit().map_err(|_| DB_ERROR)?;
        self.revision += 1;
        Ok(())
    }
    pub fn remember(&self, owner: Option<Uuid>) -> Result<()> {
        match owner {
            Some(id) => self.db.execute(
                "INSERT OR REPLACE INTO preferences VALUES('profile',?)",
                [id.to_string()],
            ),
            None => self
                .db
                .execute("DELETE FROM preferences WHERE key='profile'", []),
        }
        .map(|_| ())
        .map_err(|_| DB_ERROR.into())
    }
    pub fn remembered(&self) -> Option<Uuid> {
        let value: String = self
            .db
            .query_row(
                "SELECT value FROM preferences WHERE key='profile'",
                [],
                |r| r.get(0),
            )
            .ok()?;
        value.parse().ok()
    }
    pub fn receipts(&self, owner: &str) -> Result<Vec<(Uuid, Uuid)>> {
        let mut q = self
            .db
            .prepare("SELECT track,receipt FROM deliveries WHERE owner=?")
            .map_err(|_| DB_ERROR)?;
        let rows = q
            .query_map([owner], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|_| DB_ERROR)?;
        Ok(rows
            .flatten()
            .filter_map(|(id, r)| Some((id.parse().ok()?, r.parse().ok()?)))
            .collect())
    }
    pub fn confirmed(&self, owner: &str, receipt: Uuid) {
        let _ = self.db.execute(
            "DELETE FROM deliveries WHERE owner=? AND receipt=?",
            params![owner, receipt.to_string()],
        );
    }
}

// Only account-owned, explicitly downloaded audio is eligible. No shared cache,
// Chromium storage, device credentials or files outside the audio directory.
pub(super) struct Existing {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub seconds: u64,
}

pub(super) fn electron_files(profile: &Path, owner: Uuid) -> Result<HashMap<String, Existing>> {
    let path = profile.join("ritmiq.sqlite");
    if !path.is_file() {
        return Ok(HashMap::new());
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "No se pudo leer SQLite de Electron.")?;
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;")
        .map_err(|_| DB_ERROR)?;
    let mut stmt=db.prepare("SELECT id,yt_id,file_path,title,coalesce(artist,'Artista desconocido'),coalesce(album,'Sin álbum'),coalesce(duration_seconds,0) FROM tracks
        WHERE user_id=? AND is_downloaded=1 AND file_path IS NOT NULL AND yt_id IS NOT NULL").map_err(|_|DB_ERROR)?;
    let files = stmt
        .query_map([owner.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                Existing {
                    path: PathBuf::from(r.get::<_, String>(2)?),
                    title: r.get(3)?,
                    artist: r.get(4)?,
                    album: r.get(5)?,
                    seconds: r.get::<_, f64>(6)?.round() as u64,
                },
            ))
        })
        .map_err(|_| DB_ERROR)?;
    let audio = profile.join("audio");
    let mut out = HashMap::new();
    for row in files {
        let (id, yt, file) = row.map_err(|_| DB_ERROR)?;
        let p = &file.path;
        if !super::sync::valid_video(&yt)
            || Uuid::parse_str(&id).is_err()
            || p.parent() != Some(audio.as_path())
            || p.file_stem().and_then(|v| v.to_str()) != Some(&id)
            || !p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| crate::audio::EXTENSIONS.contains(&e))
            || !p
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            continue;
        }
        out.insert(yt, file);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_isolation_receipts_and_conflicting_writers() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Store::open(dir.path().into()).unwrap();
        let user = Uuid::new_v4();
        let owner = user.to_string();
        let mut c = db.load(&owner).unwrap();
        c.edit(None, "Prueba", None, &[]).unwrap();
        let receipt = (Uuid::new_v4(), Uuid::new_v4());
        db.save(&owner, &c, Some(receipt)).unwrap();
        db.remember(Some(user)).unwrap();
        let mut other = Store::open(dir.path().into()).unwrap();
        assert_eq!(other.remembered(), Some(user));
        assert_eq!(other.load(LOCAL).unwrap().lists.len(), 1);
        assert_eq!(other.load(&owner).unwrap().lists.len(), 2);
        db.save(&owner, &c, None).unwrap();
        assert!(other.save(&owner, &c, None).is_err());
        assert_eq!(db.receipts(&owner).unwrap(), [receipt]);
        db.confirmed(&owner, receipt.1);
        assert!(db.receipts(&owner).unwrap().is_empty());
    }
    #[test]
    fn electron_never_crosses_accounts_or_leaves_audio_dir() {
        let p = tempfile::tempdir().unwrap();
        let audio = p.path().join("audio");
        fs::create_dir(&audio).unwrap();
        let db = Connection::open(p.path().join("ritmiq.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE tracks(user_id,id,yt_id,file_path,is_downloaded,title,artist,album,duration_seconds)").unwrap();
        let uid = Uuid::new_v4();
        for i in 0..4 {
            let id = Uuid::new_v4();
            let owner = if i == 1 { Uuid::new_v4() } else { uid };
            let dir = if i == 2 { p.path() } else { &audio };
            let f = dir.join(format!("{id}.opus"));
            if i != 3 {
                fs::write(&f, b"test").unwrap();
            }
            db.execute(
                "INSERT INTO tracks VALUES(?,?,?,?,1,'Prueba',NULL,NULL,3)",
                params![
                    owner.to_string(),
                    id.to_string(),
                    format!("video{i:06}"),
                    f.to_str()
                ],
            )
            .unwrap();
        }
        assert_eq!(electron_files(p.path(), uid).unwrap().len(), 1);
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            4
        );
    }
    #[test]
    #[ignore = "Auditoría explícita de solo lectura del equipo; solo imprime totales"]
    fn audit_electron() {
        let profile = gtk::glib::user_config_dir().join("@ritmiq/desktop");
        let db = Connection::open_with_flags(
            profile.join("ritmiq.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let mut q = db
            .prepare("SELECT DISTINCT user_id FROM tracks WHERE is_downloaded=1")
            .unwrap();
        let users = q.query_map([], |r| r.get::<_, String>(0)).unwrap();
        for owner in users {
            let owner = owner.unwrap().parse().unwrap();
            let files = electron_files(&profile, owner).unwrap();
            println!("Archivos reutilizables para un perfil: {}", files.len());
        }
    }
}
