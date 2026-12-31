//! Ephemeral FTS5 index scoped to a catalogue. Clones rebuild after a merge.
use super::{catalog::Catalog, model::fold};
use rusqlite::{Connection, Result, params};
use std::{cell::OnceCell, collections::BTreeSet};

#[derive(Default)]
pub(super) struct Index(OnceCell<Option<Library>>);
impl Clone for Index {
    fn clone(&self) -> Self {
        Self::default()
    }
}
struct Library {
    db: Connection,
    words: BTreeSet<String>,
}

pub(super) fn clean(input: &str) -> String {
    fold(input)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

// One substitution, insertion, deletion or adjacent transposition. Avoid
// matching short words, where a single typo could change the entire name.
pub(super) fn close(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if a.len().abs_diff(b.len()) > 4 || a.len() > 100 || b.len() > 100 {
        return false;
    }
    let a: Vec<_> = a.chars().collect();
    let b: Vec<_> = b.chars().collect();
    let (a, b) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if a.len() < 4 || b.len() - a.len() > 1 {
        return false;
    }
    let i = a.iter().zip(b).take_while(|(l, r)| l == r).count();
    if a.len() != b.len() {
        return a[i..] == b[i + 1..];
    }
    a[i + 1..] == b[i + 1..]
        || (i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
}

impl Library {
    fn build(c: &Catalog) -> Result<Self> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch("CREATE VIRTUAL TABLE songs USING fts5(title,artist,album,prefix='2 3 4',tokenize='unicode61 remove_diacritics 2')")?;
        let tx = db.transaction()?;
        let mut words = BTreeSet::new();
        {
            let mut add =
                tx.prepare("INSERT INTO songs(rowid,title,artist,album) VALUES(?,?,?,?)")?;
            for (id, m) in c.media.iter().enumerate() {
                let [title, artist, album] = [&m.title, &m.artist, &m.album].map(|s| clean(s));
                for field in [&title, &artist, &album] {
                    words.extend(
                        field
                            .split_whitespace()
                            .filter(|s| s.len() >= 4)
                            .map(str::to_owned),
                    );
                }
                add.execute(params![id as i64 + 1, title, artist, album])?;
            }
        }
        tx.commit()?;
        Ok(Self { db, words })
    }

    fn query(&self, terms: &[&str], fuzzy: bool) -> Result<Vec<usize>> {
        let expr = terms
            .iter()
            .map(|term| {
                let mut variants = vec![format!("\"{term}\"*")];
                if fuzzy && term.len() >= 4 && !self.words.contains(*term) {
                    variants.extend(
                        self.words
                            .iter()
                            .filter(|w| close(term, w))
                            .take(8)
                            .map(|w| format!("\"{w}\"")),
                    );
                }
                format!("({})", variants.join(" OR "))
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut stmt = self.db.prepare_cached(
            "SELECT rowid-1 FROM songs WHERE songs MATCH ? ORDER BY bm25(songs,5.0,3.0,1.0),rowid",
        )?;
        stmt.query_map([expr], |r| r.get::<_, i64>(0).map(|id| id as usize))?
            .collect()
    }
}
impl Index {
    pub fn find(&self, c: &Catalog, query: &str) -> Vec<usize> {
        let available = |id: &usize| {
            c.library.contains(id)
                || (c.media[*id].path.is_none() && !c.cloud.tracks.contains_key(id))
        };
        if query.trim().is_empty() {
            return (0..c.media.len()).filter(available).collect();
        }
        let q = clean(query);
        let terms: Vec<_> = q.split_whitespace().take(20).collect();
        if terms.is_empty() {
            return vec![];
        }
        if let Some(db) = self.0.get_or_init(|| Library::build(c).ok()) {
            for fuzzy in [false, true] {
                if let Ok(mut ids) = db.query(&terms, fuzzy) {
                    ids.retain(available);
                    if !ids.is_empty() {
                        ids.sort_by_cached_key(|&id| {
                            let m = &c.media[id];
                            (clean(&m.title) != q, clean(&m.artist) != q)
                        });
                        return ids;
                    }
                }
            }
        }
        // Preserve substring matches (including scripts without spaces).
        (0..c.media.len())
            .filter(available)
            .filter(|&id| {
                let t = &c.media[id];
                let line = clean(&format!("{} {} {}", t.title, t.artist, t.album));
                terms.iter().all(|word| line.contains(word))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Release benchmark against the remembered local catalogue, read-only"]
    fn measure_search() {
        use super::super::{ranking, social::Shared};
        use std::{collections::HashMap, time::Instant};
        let db = rusqlite::Connection::open_with_flags(
            gtk::glib::user_data_dir().join("ritmiq-native/library.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let json:String=db.query_row("SELECT snapshot FROM profiles WHERE owner=(SELECT value FROM preferences WHERE key='profile')",[],|row|row.get(0)).unwrap();
        let c: Catalog = serde_json::from_str(&json).unwrap();
        let queries = c
            .media
            .iter()
            .enumerate()
            .filter(|(i, m)| c.library.contains(i) && !m.title.is_empty() && !m.artist.is_empty())
            .take(200)
            .map(|(i, m)| (i, format!("{} {}", m.artist, m.title)))
            .collect::<Vec<_>>();
        let start = Instant::now();
        let _ = c.matches("test");
        let build = start.elapsed();
        let mut times = Vec::new();
        let mut top = 0;
        for (i, q) in &queries {
            let start = Instant::now();
            let ids = c.matches(q);
            times.push(start.elapsed());
            if ids.first().is_some_and(|id| {
                c.media[*id].title == c.media[*i].title && c.media[*id].artist == c.media[*i].artist
            }) {
                top += 1;
            }
        }
        times.sort();
        println!(
            "FTS: {} pistas · preparación {build:?} · mediana {:?} · p95 {:?} · coincidencia local exacta {top}/{}",
            c.library.len(),
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            queries.len()
        );
        let mut tracks: Vec<_> = queries
            .iter()
            .take(100)
            .map(|(id, _)| Shared {
                yt_id: format!("demo{id:07}"),
                title: c.media[*id].title.clone(),
                artist: Some(c.media[*id].artist.clone()),
                duration_seconds: Some(c.media[*id].seconds),
            })
            .collect();
        let refs = tracks
            .iter()
            .take(16)
            .map(|t| ranking::Reference {
                title: t.title.clone(),
                artist: t.artist.clone().unwrap(),
                seconds: t.duration_seconds.unwrap(),
                source: "local".into(),
                isrc: None,
                album: String::new(),
            })
            .collect::<Vec<_>>();
        let start = Instant::now();
        for (_, query) in queries.iter().take(20) {
            ranking::rank(query, &mut tracks, &mut HashMap::new(), &refs);
        }
        println!(
            "100 candidatos y 16 referencias: {:?} por consulta",
            start.elapsed() / 20
        );
    }
    #[test]
    fn combined_words_typos_and_isolation() {
        let mut c = Catalog::default();
        let m = &mut c.media[0];
        m.title = "Música ligera".into();
        m.artist = "Soda Estéreo".into();
        for q in [
            "soda ligera",
            "ligera musica estereo",
            "SODA estreo",
            "muisca ligera",
            "soda lig",
        ] {
            assert!(c.matches(q).contains(&0), "{q}");
        }
        assert!(c.index.0.get().unwrap().is_some());
        assert!(c.matches("\" OR * ").len() <= c.media.len());
        assert!(c.clone().index.0.get().is_none());
        assert!(Catalog::local().matches("soda").is_empty());
        assert!(close("linkin", "linking") && close("billie", "bilie") && close("park", "parc"));
        assert!(!close("bad", "bag"));
    }
}
