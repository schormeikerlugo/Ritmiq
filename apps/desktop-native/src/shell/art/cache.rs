//! Compressed, content-addressed artwork. Only workers open the profile database.
use super::{Pixels, decode_at};
use gtk::{
    gdk_pixbuf::{Colorspace, Pixbuf},
    glib,
};
use rusqlite::{Connection, params};
use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const LIMIT: i64 = 256 * 1024 * 1024;
pub(super) fn digest(data: &[u8]) -> String {
    glib::compute_checksum_for_data(glib::ChecksumType::Sha256, data)
        .unwrap()
        .to_string()
}

pub(super) struct Disk {
    path: PathBuf,
    connection: Mutex<Option<Connection>>,
    generation: AtomicU64,
    gates: [Mutex<()>; 32],
}
impl Default for Disk {
    fn default() -> Self {
        Self::new(profile("local"))
    }
}
pub(super) fn profile(owner: &str) -> PathBuf {
    glib::user_cache_dir()
        .join("ritmiq-native/artwork")
        .join(digest(owner.as_bytes()))
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum State {
    Fresh,
    Stale,
    Missing,
}

impl Disk {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: Mutex::default(),
            generation: AtomicU64::default(),
            gates: Default::default(),
        }
    }
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub fn gate(&self, key: &str) -> std::sync::MutexGuard<'_, ()> {
        let index = key
            .bytes()
            .fold(0usize, |x, b| x.wrapping_mul(31).wrapping_add(b as usize));
        self.gates[index % self.gates.len()]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }
    fn with<T>(&self, op: impl FnOnce(&mut Connection) -> rusqlite::Result<T>) -> Option<T> {
        let mut slot = self.connection.lock().ok()?;
        if slot.is_none() {
            super::super::store::private_dir(&self.path).ok()?;
            let file = self.path.join("artwork.sqlite3");
            if file.is_symlink() {
                return None;
            }
            let db = Connection::open(file).ok()?;
            db.busy_timeout(Duration::from_secs(2)).ok()?;
            db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
                PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;
                CREATE TABLE IF NOT EXISTS images(
                    hash TEXT PRIMARY KEY, category TEXT NOT NULL, used INTEGER NOT NULL,
                    data BLOB NOT NULL, thumb BLOB, medium BLOB);
                CREATE TABLE IF NOT EXISTS links(
                    key TEXT PRIMARY KEY, hash TEXT NOT NULL REFERENCES images(hash) ON DELETE CASCADE,
                    expires INTEGER NOT NULL,pinned INTEGER NOT NULL DEFAULT 0);
                CREATE INDEX IF NOT EXISTS links_hash ON links(hash);").ok()?;
            *slot = Some(db);
        }
        op(slot.as_mut()?).ok()
    }
    pub fn states(&self, keys: &[String]) -> Vec<State> {
        self.with(|db| {
            let mut query =
                db.prepare_cached("SELECT expires>unixepoch() FROM links WHERE key=?")?;
            Ok(keys
                .iter()
                .map(|k| match query.query_row([k], |r| r.get::<_, bool>(0)) {
                    Ok(true) => State::Fresh,
                    Ok(false) => State::Stale,
                    _ => State::Missing,
                })
                .collect())
        })
        .unwrap_or_else(|| vec![State::Missing; keys.len()])
    }
    pub fn pin_downloads(&self, keys: &[String]) {
        self.with(|db| {
            let tx = db.transaction()?;
            tx.execute("UPDATE links SET pinned=0 WHERE pinned=1", [])?;
            {
                let mut pin = tx.prepare("UPDATE links SET pinned=1 WHERE key=?")?;
                for key in keys {
                    pin.execute([key])?;
                }
            }
            tx.commit()
        });
    }
    pub fn load(&self, key: &str, size: i32) -> Option<Pixels> {
        let (hash, bytes, variant): (String, Vec<u8>, bool) = self.with(|db| {
            let row = db.query_row(
                "SELECT hash,CASE ?2 WHEN 96 THEN coalesce(thumb,data)
                 WHEN 320 THEN coalesce(medium,data) ELSE data END,
                 CASE ?2 WHEN 96 THEN thumb IS NOT NULL WHEN 320 THEN medium IS NOT NULL ELSE 1 END
                 FROM images JOIN links USING(hash) WHERE key=?1",
                params![key, size],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            db.execute(
                "UPDATE images SET used=unixepoch() WHERE hash=? AND used<unixepoch()-3600",
                [&row.0],
            )?;
            Ok(row)
        })?;
        let Some(pixels) = decode_at(bytes, size) else {
            self.with(|db| db.execute("DELETE FROM images WHERE hash=?", [hash]));
            return None;
        };
        if !variant && let Some(encoded) = encode(&pixels) {
            let sql = if size == 96 {
                "UPDATE images SET thumb=? WHERE hash=?"
            } else {
                "UPDATE images SET medium=? WHERE hash=?"
            };
            self.with(|db| db.execute(sql, params![encoded, hash]));
        }
        Some(pixels)
    }
    pub fn link(&self, key: &str, alias: &str, pin: bool, version: u64) {
        self.with(|db| {
            if self.generation() != version {
                return Ok(0);
            }
            db.execute(
                "INSERT OR REPLACE INTO links(key,hash,expires,pinned)
                SELECT ?1,hash,expires,?2 FROM links WHERE key=?3 AND expires>unixepoch()",
                params![key, pin, alias],
            )
        });
    }
    pub fn store(&self, entry: Entry<'_>, pixels: &Pixels, version: u64) {
        if self.generation() != version {
            return;
        }
        let hash = digest(pixels.3.as_ref());
        let Some(bytes) = encode(pixels) else { return };
        self.with(|db|{
            if self.generation()!=version{return Ok(());}
            let tx=db.transaction()?;
            tx.execute("INSERT OR IGNORE INTO images(hash,category,used,data) VALUES(?,?,unixepoch(),?)",
                params![hash,entry.category,bytes])?;
            for key in [Some(entry.key),entry.alias].into_iter().flatten(){
                tx.execute("INSERT OR REPLACE INTO links(key,hash,expires,pinned) VALUES(?,?,unixepoch()+?,?)",
                    params![key,hash,entry.ttl,entry.pin && key==entry.key])?;
            }
            tx.commit()?;
            let allocated:i64=db.query_row("SELECT (page_count-freelist_count)*page_size FROM pragma_page_count,pragma_freelist_count,pragma_page_size",[],|r|r.get(0))?;
            if allocated>LIMIT {trim(db,LIMIT*9/10)?;}
            Ok(())
        });
    }
    pub fn manage(&self, clear: bool, optimize: bool) -> Option<String> {
        if clear {
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
        self.with(|db|{
            if clear{db.execute("DELETE FROM images",[])?;}
            else if optimize{
                db.execute("DELETE FROM links WHERE pinned=0 AND expires<unixepoch()-7*86400",[])?;
                trim(db,LIMIT*3/4)?;
            }
            if clear||optimize{db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;}
            let mut stmt=db.prepare("SELECT category,sum(length(data)+coalesce(length(thumb),0)+coalesce(length(medium),0)) FROM images GROUP BY category ORDER BY category")?;
            let rows=stmt.query_map([],|r|Ok(format!("{}: {:.1} MiB",r.get::<_,String>(0)?,r.get::<_,i64>(1)? as f64/1048576.)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(if rows.is_empty(){"Sin imágenes guardadas".into()}else{rows.join(" · ")})
        })
    }
}

pub(super) struct Entry<'a> {
    pub key: &'a str,
    pub alias: Option<&'a str>,
    pub pin: bool,
    pub category: &'static str,
    pub ttl: i64,
}

fn trim(db: &mut Connection, limit: i64) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM images WHERE NOT EXISTS(SELECT 1 FROM links WHERE links.hash=images.hash)",
        [],
    )?;
    db.execute(
        "DELETE FROM images WHERE hash IN (SELECT hash FROM (
        SELECT hash, sum(length(data)+coalesce(length(thumb),0)+coalesce(length(medium),0))
        OVER (ORDER BY used DESC,hash) AS total FROM images WHERE NOT EXISTS
        (SELECT 1 FROM links WHERE links.hash=images.hash AND pinned=1)) WHERE total>?)",
        [limit],
    )?;
    Ok(())
}
fn encode(pixels: &Pixels) -> Option<Vec<u8>> {
    let (w, h, stride, bytes) = pixels;
    let pix = Pixbuf::from_bytes(bytes, Colorspace::Rgb, true, 8, *w, *h, *stride as i32);
    pix.save_to_bufferv("webp", &[])
        .or_else(|_| pix.save_to_bufferv("png", &[]))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_sizes_aliases_expiry_and_clear() {
        let tmp = tempfile::tempdir().unwrap();
        let open = || Disk::new(tmp.path().to_owned());
        let pixels = decode_at(
            include_bytes!("../../../../../packages/ui/src/assets/icon-mark.png").to_vec(),
            640,
        )
        .unwrap();
        let db = open();
        db.store(
            Entry {
                key: "track",
                alias: Some("album"),
                pin: true,
                category: "Portadas",
                ttl: 3600,
            },
            &pixels,
            0,
        );
        drop(db);
        let db = open();
        db.link("track2", "album", false, 0);
        for size in [96, 320, 640] {
            let image = db.load("track2", size).unwrap();
            assert_eq!(image.0, size);
            assert_eq!(image.1, size);
        }
        assert_eq!(
            db.with(|db| db.query_row("SELECT count(*) FROM images", [], |r| r.get::<_, i64>(0))),
            Some(1)
        );
        db.with(|db| db.execute("UPDATE links SET expires=0", []));
        assert_eq!(db.states(&["track".into()]), [State::Stale]);
        db.manage(false, true).unwrap();
        assert!(db.load("track", 96).is_some());
        db.manage(true, false).unwrap();
        db.store(
            Entry {
                key: "late",
                alias: None,
                pin: false,
                category: "Portadas",
                ttl: 60,
            },
            &pixels,
            0,
        );
        assert!(db.load("track", 96).is_none() && db.load("late", 96).is_none());
    }
}
