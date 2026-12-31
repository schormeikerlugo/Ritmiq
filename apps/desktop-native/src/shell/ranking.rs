//! Musical identity, edition and duration are independent pieces of evidence.
use super::{
    search_index::{clean, close},
    social::Shared,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const TYPES: &[(&str, &[&str])] = &[
    (
        "En vivo",
        &[
            "live",
            "en vivo",
            "live concert",
            "concierto",
            "directo",
            "live session",
        ],
    ),
    (
        "Acústica",
        &["acoustic", "acustico", "acustica", "unplugged"],
    ),
    ("Remix", &["remix", "remixed", "mashup", "bootleg"]),
    ("Instrumental", &["instrumental"]),
    ("Karaoke", &["karaoke", "backing track"]),
    ("Cover", &["cover", "tribute", "tributo"]),
    (
        "Velocidad modificada",
        &["slowed", "sped up", "nightcore", "speed up", "reverb"],
    ),
    (
        "Extendida",
        &[
            "extended",
            "long version",
            "version extendida",
            "short film",
        ],
    ),
    ("Edición de radio", &["radio edit", "radio version"]),
    (
        "Remasterizada",
        &["remastered", "remaster", "remasterizado"],
    ),
    (
        "Vídeo",
        &[
            "official music video",
            "official video",
            "video oficial",
            "videoclip",
            "music video",
            "video musical",
        ],
    ),
    ("Letra", &["lyrics", "lyric video", "letra", "subtitulado"]),
    (
        "Otro contenido",
        &[
            "reaction",
            "reaccion",
            "tutorial",
            "interview",
            "entrevista",
            "full album",
            "10 hours",
            "1 hour",
            "trailer",
        ],
    ),
];
fn contains(text: &str, term: &str) -> bool {
    !term.is_empty()
        && text.match_indices(term).any(|(i, _)| {
            (i == 0 || text.as_bytes()[i - 1] == b' ')
                && text
                    .as_bytes()
                    .get(i + term.len())
                    .is_none_or(|b| *b == b' ')
        })
}
pub(super) fn compatible(query: &str, kind: &str) -> bool {
    match edition(&clean(query)) {
        Some(want) => want == kind,
        None => {
            !TYPES.iter().any(|(variant, _)| *variant == kind)
                || matches!(kind, "Letra" | "Remasterizada")
        }
    }
}
fn edition(text: &str) -> Option<&'static str> {
    TYPES
        .iter()
        .find(|(_, words)| words.iter().any(|w| contains(text, w)))
        .map(|(name, _)| *name)
}

fn base(s: &str) -> String {
    let mut name = clean(s);
    for noise in [
        "official audio",
        "audio oficial",
        "official visualizer",
        "visualizer",
        "official music video",
        "music video",
        "official video",
        "video oficial",
        "lyric video",
        "lyrics",
        "letra",
        "videoclip",
        "4k",
        "hd",
        "hq",
    ] {
        if let Some(short) = name.strip_suffix(noise).and_then(|s| s.strip_suffix(' ')) {
            name = short.to_owned();
        }
    }
    name
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Evidence {
    #[serde(default)]
    pub artist_id: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub separate: bool,
    pub raw: String,
    pub channel: String,
    pub album: String,
    pub music: bool,
    pub verified: bool,
    pub known: bool,
    pub approved: bool,
    pub warning: bool,
    pub reference: Option<u64>,
    pub source: String,
    pub isrc: Option<String>,
    pub score: i32,
    pub kind: String,
    pub group: String,
}
// A weak candidate must not fill an empty song shelf just because it repeats the artist.
fn compilation(raw: &str) -> bool {
    const MARKERS: &[&str] = &[
        "full album",
        "album completo",
        "full ep",
        "full discography",
        "discografia completa",
        "playlist",
        "play list",
        "recopilacion",
        "compilation",
        "greatest hits",
        "best songs",
        "best of",
        "top hits",
        "dj set",
        "full concert",
        "concierto completo",
        "full show",
        "non stop",
        "nonstop",
        "megamix",
        "mega mix",
        "continuous mix",
        "mix music",
        "songs mix",
        "on repeat",
        "loop",
        "hour mix",
        "hours mix",
        "1 hour",
        "10 hours",
        "una hora",
        "1 hora",
        "24 7",
        "teaser",
        "preview",
        "shorts",
        "fragmento",
    ];
    MARKERS.iter().any(|marker| contains(raw, marker))
        || raw
            .split_whitespace()
            .zip(raw.split_whitespace().skip(1))
            .any(|(a, b)| a.parse::<u32>().is_ok() && matches!(b, "horas" | "hours" | "hrs"))
}
fn separate(raw: &str, duration: Option<u64>, e: &Evidence) -> bool {
    let seconds = duration.unwrap_or_default();
    let confirmed = e.approved
        || e.reference
            .is_some_and(|s| seconds > 0 && s.abs_diff(seconds) <= 5);
    if compilation(raw)
        && !(confirmed && e.music)
        && !(e.music
            && (30..480).contains(&seconds)
            && !e.album.is_empty()
            && !contains(raw, "full album")
            && !contains(raw, "playlist"))
    {
        return true;
    }
    let topic = e.channel.to_lowercase().ends_with(" - topic");
    match seconds {
        0 => !(e.music || e.approved || topic),
        1..=29 => !(confirmed || e.music || topic),
        30..=479 => false,
        480..=899 => {
            !confirmed
                && !e.music
                && !topic
                && (contains(raw, "mix")
                    || contains(raw, "session")
                    || e.reference.is_some_and(|s| seconds.abs_diff(s) > 60))
        }
        900..=1499 => !(confirmed || e.music || topic && !e.album.is_empty()),
        _ => {
            !(confirmed
                || e.music
                    && !e.album.is_empty()
                    && !contains(raw, "mix")
                    && !contains(raw, "session")
                    && e.reference.is_none())
        }
    }
}
pub(super) fn local_song(m: &super::catalog::Media) -> bool {
    !compilation(&clean(&m.title))
        && (m.seconds < 900 || (!m.album.is_empty() && m.album != "Sin álbum"))
}
impl Evidence {
    pub fn merge(&mut self, v: &Value, known: bool) {
        if let Some(id) = v["artistId"].as_str().filter(|s| s.starts_with("UC")) {
            self.artist_id = Some(id.to_owned());
        }
        if let Some(url) = v["albumCover"]
            .as_str()
            .filter(|s| super::music::valid_art(s))
        {
            self.cover = Some(url.to_owned());
        }
        let text = |key: &str| v[key].as_str().unwrap_or_default().trim().to_owned();
        if !text("rawTitle").is_empty() {
            self.raw = text("rawTitle");
        }
        if !text("rawUploader").is_empty() {
            self.channel = text("rawUploader");
        }
        if !text("album").is_empty() {
            self.album = text("album");
        }
        self.verified |= v["verified"] == true;
        self.music |= v["musicTrack"] == true;
        self.known |= known;
        self.approved |= v["approved"] == true;
        self.warning |= v["warning"] == true;
    }
    pub fn caption(&self, track: &Shared) -> String {
        let mut parts = vec![track.artist.clone().unwrap_or_else(|| "YouTube".into())];
        if !self.album.is_empty() {
            parts.push(self.album.clone());
        }
        if !self.kind.is_empty() {
            parts.push(self.kind.clone());
        }
        if let (Some(seconds), Some(reference)) = (track.duration_seconds, self.reference) {
            let d = seconds as i64 - reference as i64;
            if d.abs() > 5 {
                parts.push(format!("{d:+} s frente a la edición"));
            }
        }
        if self.warning {
            parts.push("Audio reportado y revisado".into());
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Deserialize, Serialize, Debug)]
pub(super) struct Reference {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    pub seconds: u64,
    pub source: String,
    #[serde(default)]
    pub isrc: Option<String>,
}

fn words(text: &str) -> HashSet<&str> {
    text.split_whitespace().collect()
}
fn overlap(a: &str, b: &str) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.;
    }
    if a == b {
        return 1.;
    }
    let (a, b) = (words(a), words(b));
    2. * a.intersection(&b).count() as f32 / (a.len() + b.len()).max(1) as f32
}
fn select_reference<'a>(
    refs: &'a [Reference],
    title: &str,
    artist: &str,
    album: &str,
    version: Option<&str>,
) -> Option<&'a Reference> {
    let specific = version.filter(|v| !matches!(*v, "Vídeo" | "Letra"));
    let mut best = None;
    let mut highest = 0;
    let mut ambiguous = false;
    for r in refs {
        if r.seconds == 0 || r.seconds > 86400 || edition(&clean(&r.title)) != specific {
            continue;
        }
        let ts = overlap(title, &base(&r.title));
        let a = overlap(artist, &clean(&r.artist));
        if ts < 0.82 || a < 0.65 {
            continue;
        }
        let score = (ts * 50. + a * 35. + overlap(album, &clean(&r.album)) * 15.).round() as i32;
        if score > highest {
            highest = score;
            best = Some(r);
            ambiguous = false;
        } else if score == highest
            && best.is_some_and(|b: &Reference| b.seconds.abs_diff(r.seconds) > 5)
        {
            ambiguous = true;
        }
    }
    if ambiguous { None } else { best }
}

pub(super) fn rank(
    query: &str,
    tracks: &mut [Shared],
    metadata: &mut HashMap<String, Evidence>,
    refs: &[Reference],
) {
    let query = clean(query);
    let intent = edition(&query).or_else(|| contains(&query, "video").then_some("Vídeo"));
    let tokens = words(&query);
    for t in tracks.iter() {
        let e = metadata.entry(t.yt_id.clone()).or_default();
        let title = base(&t.title);
        let artist = clean(t.artist.as_deref().unwrap_or_default());
        let raw = clean(&format!("{} {}", e.raw, t.title));
        let variant = edition(&raw);
        let topic = e.channel.to_lowercase().ends_with(" - topic");
        let official = contains(&raw, "official audio") || contains(&raw, "audio oficial");
        let album = clean(&e.album);
        let all = format!("{title} {artist} {album} {raw}");
        let candidates = words(&all);
        let hits = tokens
            .iter()
            .map(|q| {
                if candidates.contains(q) {
                    1.0
                } else if candidates.iter().any(|w| w.starts_with(q) || close(q, w)) {
                    0.78
                } else {
                    0.
                }
            })
            .sum::<f32>()
            / tokens.len().max(1) as f32;
        let title_match = if contains(&query, &title) && !title.is_empty() {
            1.
        } else {
            overlap(&title, &query)
        };
        let artist_match = if contains(&query, &artist) && !artist.is_empty() {
            1.
        } else {
            overlap(&artist, &query)
        };
        let mut score = (hits * 32. + title_match * 10. + artist_match * 8.).round() as i32;
        // A correct runtime cannot rescue an unrelated song. In particular,
        // don't let a well-tagged different artist outrank a strong title hit.
        if hits < 0.5 {
            score -= 60;
        } else if hits < 0.75 {
            score -= 22;
        }
        if !album.is_empty() && contains(&query, &album) {
            score += 10;
        }
        score += if e.music {
            15
        } else if topic {
            13
        } else if official {
            10
        } else if e.verified {
            6
        } else {
            0
        };
        if e.known {
            score += 2;
        }
        if e.approved {
            score += 8;
        }
        if e.warning {
            score -= 36;
        }
        score += match (intent, variant) {
            (Some(wanted), Some(v)) if wanted == v => 22,
            (Some(_), _) => -23,
            (None, Some("Vídeo")) => -14,
            (None, Some("Letra" | "Remasterizada")) => -4,
            (None, Some("Otro contenido")) => -55,
            (None, Some(_)) => -32,
            _ => 0,
        };
        let reference = select_reference(refs, &title, &artist, &album, variant);
        e.reference = reference.map(|r| r.seconds);
        e.source = reference.map(|r| r.source.clone()).unwrap_or_default();
        e.isrc = reference.and_then(|r| r.isrc.clone());
        if let Some(r) = reference
            && e.album.is_empty()
        {
            e.album.clone_from(&r.album);
        }
        let delta = t
            .duration_seconds
            .filter(|n| *n > 0)
            .zip(e.reference)
            .map(|(a, b)| a.abs_diff(b));
        e.separate = separate(&raw, t.duration_seconds, e);
        if e.separate {
            score -= 150;
        }
        if e.music && variant.is_none() {
            score += 10;
        }
        if artist == query {
            score += 28;
        }
        if !e.music
            && !e.approved
            && delta.is_none()
            && t.duration_seconds.is_some_and(|n| n >= 480)
        {
            score -= 12;
        }
        score += match delta {
            Some(0..=2) => 25,
            Some(3..=5) => 19,
            Some(6..=10) => 6,
            Some(11..=20) => -10,
            Some(_) => -34,
            None => 0,
        };
        e.kind = variant
            .unwrap_or(if e.music {
                "YouTube Music"
            } else if topic {
                "Canal Topic"
            } else if official {
                "Audio oficial"
            } else if e.verified {
                "Canal de artista"
            } else {
                "YouTube"
            })
            .to_owned();
        e.score = score;
        e.group = if artist.is_empty() {
            t.yt_id.clone()
        } else {
            let mut family = title.clone();
            if let Some((_, aliases)) = TYPES.iter().find(|(name, _)| Some(*name) == variant) {
                for alias in *aliases {
                    if let Some(short) =
                        family.strip_suffix(alias).and_then(|n| n.strip_suffix(' '))
                    {
                        family = short.to_owned();
                        break;
                    }
                }
            }
            format!("{artist}\0{family}")
        };
    }
    tracks.sort_by_key(|t| std::cmp::Reverse(metadata[&t.yt_id].score));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screenshot_keeps_one_song_and_ten_long_results_separate() {
        let cases = [
            ("Apocalypse", 291),
            ("late night playlist", 3350),
            ("Late Night Drive Songs", 1593),
            ("Feeling Good Mix 6", 3391),
            ("Deep Feelings Mix 2025", 7971),
            ("3 Hours Mix Music", 13103),
            ("Billie Eilish Cigarettes After Sex", 5549),
            ("Private session live Paris", 3944),
            ("Cigarettes After Sex (Full Album)", 2802),
            ("Cry (Full Album)", 2421),
            ("X's (Full Album)", 2266),
        ];
        let mut tracks: Vec<_> = cases
            .iter()
            .enumerate()
            .map(|(i, (title, n))| Shared {
                yt_id: format!("demo{i:07}"),
                title: format!("Cigarettes After Sex — {title}"),
                artist: Some("Canal".into()),
                duration_seconds: Some(*n),
            })
            .collect();
        let mut evidence = HashMap::new();
        rank("Cigarettes After Sex", &mut tracks, &mut evidence, &[]);
        let primary = tracks
            .iter()
            .filter(|t| !evidence[&t.yt_id].separate)
            .collect::<Vec<_>>();
        assert_eq!(primary.len(), 1);
        assert!(primary[0].title.contains("Apocalypse"));
    }
    #[test]
    fn duration_rules_preserve_long_album_tracks_and_short_interludes() {
        let mut e = Evidence::default();
        for n in [12, 900, 1500, 2000] {
            assert!(separate("song", Some(n), &e));
        }
        assert!(!separate("original mix", Some(283), &e));
        assert!(separate("greatest hits", Some(370), &e));
        e.music = true;
        assert!(!separate("intro", Some(15), &e));
        assert!(separate("dj set", Some(3850), &e));
        e.reference = Some(2204);
        assert!(!separate("suite", Some(2205), &e));
        assert!(separate("suite", Some(3811), &e));
    }
    #[test]
    fn edition_regression_matrix() {
        let songs = [
            ("Horizonte", "Atlas Sur"),
            ("Música ligera", "Estéreo"),
            ("Otra vez", "Neón"),
            ("月の光", "青空"),
            ("오늘 밤", "별빛"),
            ("Tierra y mar", "Río Norte"),
            ("Stay", "Blue Lake"),
            ("Cœur à cœur", "Étienne"),
            ("Sin señal", "Luz Polar"),
            ("Norte", "La Ruta"),
            ("Bajo el sol", "El Faro"),
            ("Early Rain", "Cloud Nine"),
            ("Vuelta a casa", "Ámbar"),
            ("Circuito", "Nébula"),
            ("Uma noite", "João"),
            ("Mapa", "Luz y Mar"),
            ("Fuego", "Rosa"),
            ("Fluir", "Zeta"),
            ("No estás", "Sol"),
            ("El último tren", "Andén"),
        ];
        let cases = [
            ("Official Music Video", "", false, 36),
            ("Live", "en vivo", true, 65),
            ("Karaoke", "", false, 0),
            ("Cover", "", false, 0),
            ("Remix", "remix", true, 25),
            ("Acoustic", "acústico", true, 7),
            ("Slowed", "", false, 15),
            ("Instrumental", "instrumental", true, 1),
            ("Official Audio", "", false, 25),
            ("Full Album", "", false, 600),
        ];
        let mut passed = 0;
        for (i, (title, artist)) in songs.into_iter().enumerate() {
            let duration = 130 + i as u64 * 7;
            let reference = Reference {
                title: title.into(),
                artist: artist.into(),
                album: "Edición".into(),
                seconds: duration,
                source: "Prueba".into(),
                isrc: None,
            };
            for (j, (variant, request, alternative, extra)) in cases.into_iter().enumerate() {
                let mut entries = vec![
                    Shared {
                        yt_id: "demo0000001".into(),
                        title: title.into(),
                        artist: Some(artist.into()),
                        duration_seconds: Some(duration + extra),
                    },
                    Shared {
                        yt_id: "demo0000002".into(),
                        title: title.into(),
                        artist: Some(artist.into()),
                        duration_seconds: Some(duration),
                    },
                    Shared {
                        yt_id: "demo0000003".into(),
                        title: title.into(),
                        artist: Some("Otro intérprete".into()),
                        duration_seconds: Some(duration),
                    },
                ];
                let mut meta = HashMap::from([
                    (
                        "demo0000001".into(),
                        Evidence {
                            raw: format!("{artist} - {title} ({variant})"),
                            verified: true,
                            ..Default::default()
                        },
                    ),
                    (
                        "demo0000002".into(),
                        Evidence {
                            channel: format!("{artist} - Topic"),
                            ..Default::default()
                        },
                    ),
                    (
                        "demo0000003".into(),
                        Evidence {
                            music: true,
                            ..Default::default()
                        },
                    ),
                ]);
                let q = if i % 2 == 0 {
                    format!("{artist} {title} {request}")
                } else {
                    format!("{title} {artist} {request}")
                };
                entries.rotate_left((i + j) % 3);
                rank(
                    &q,
                    &mut entries,
                    &mut meta,
                    std::slice::from_ref(&reference),
                );
                let wanted = if alternative {
                    "demo0000001"
                } else {
                    "demo0000002"
                };
                if entries[0].yt_id == wanted {
                    passed += 1;
                } else {
                    eprintln!("Fallo: {q} · {variant}");
                }
            }
        }
        println!("Primer resultado en matriz sintética: {passed}/200");
        assert!(passed >= 190);
    }
    #[test]
    fn no_duration_when_two_editions_disagree() {
        let mut a = Reference {
            title: "Arena".into(),
            artist: "Luz".into(),
            album: "Uno".into(),
            source: "A".into(),
            seconds: 190,
            isrc: None,
        };
        let mut refs = vec![a.clone()];
        a.album = "Dos".into();
        a.seconds = 215;
        refs.push(a);
        assert!(select_reference(&refs, "arena", "luz", "", None).is_none());
        assert_eq!(
            select_reference(&refs, "arena", "luz", "dos", None)
                .unwrap()
                .seconds,
            215
        );
    }
}
