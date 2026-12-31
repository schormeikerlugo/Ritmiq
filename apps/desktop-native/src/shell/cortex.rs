//! Cortex only gets catalog identities. Credentials never travel over LAN;
//! the remote transport uses a short-lived URL authorized by sign-stream.
use super::{
    remote::{CORTEX, Session},
    store::{Result, private_dir},
    sync::{Identity, valid_video},
};
use reqwest::{Url, blocking::Response};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Duration,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

pub(super) const HOME: &str = "http://192.168.50.10:3939";

pub(super) fn available(http: &reqwest::blocking::Client) -> bool {
    health(http, HOME)
}
pub(super) fn health(http: &reqwest::blocking::Client, base: &str) -> bool {
    http.get(format!("{base}/health"))
        .timeout(Duration::from_secs(1))
        .send()
        .ok()
        .filter(|r| r.status() == 200)
        .and_then(|r| serde_json::from_reader::<_, serde_json::Value>(r.take(4096)).ok())
        .is_some_and(|v| v["ok"] == true && v["service"] == "ritmiq")
}
const MAX: u64 = 512 * 1024 * 1024;
const INVALID: &str = "Cortex devolvió un audio incompleto o no válido.";
const IO: &str = "No se pudo guardar la descarga. Comprueba el espacio disponible.";

#[derive(Default)]
pub(super) struct Progress {
    pub cancelled: AtomicBool,
    pub percent: AtomicUsize,
}
impl Progress {
    pub fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err("Transferencia cancelada.".into())
        } else {
            Ok(())
        }
    }
}

pub(super) struct Transfer {
    pub file: NamedTempFile,
    pub receipt: Option<Uuid>,
}

pub(super) fn destination(dir: &Path, owner: Uuid, yt: &str) -> Result<PathBuf> {
    if !valid_video(yt) {
        return Err("Identificador de audio inválido.".into());
    }
    Ok(dir
        .join("audio")
        .join(owner.to_string())
        .join(format!("{yt}.m4a")))
}

fn receive(mut response: Response, dir: &Path, progress: &Progress) -> Result<Transfer> {
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let size = response.content_length().unwrap_or_default();
    if response.status() != 200
        || !(12..=MAX).contains(&size)
        || !matches!(
            mime.as_str(),
            "audio/mp4" | "video/mp4" | "audio/m4a" | "audio/x-m4a"
        )
    {
        return Err(INVALID.into());
    }
    let receipt = response
        .headers()
        .get("x-ritmiq-delivery")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok());
    private_dir(dir)?;
    let mut file = tempfile::Builder::new()
        .prefix(".ritmiq-")
        .suffix(".m4a")
        .tempfile_in(dir)
        .map_err(|_| IO)?;
    let mut bytes = 0u64;
    let mut chunk = [0; 65536];
    loop {
        progress.check()?;
        let n = response.read(&mut chunk).map_err(|_| INVALID)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > size {
            return Err(INVALID.into());
        }
        file.write_all(&chunk[..n]).map_err(|_| IO)?;
        progress
            .percent
            .store((bytes * 99 / size) as usize, Ordering::Relaxed);
    }
    if bytes != size {
        return Err(INVALID.into());
    }
    file.rewind().map_err(|_| IO)?;
    let mut header = vec![0; 16384.min(size as usize)];
    file.read_exact(&mut header).map_err(|_| IO)?;
    if &header[4..8] != b"ftyp"
        || !(12..=size).contains(&(u32::from_be_bytes(header[..4].try_into().unwrap()) as u64))
    {
        return Err(INVALID.into());
    }
    if let Some(pos) = dash_offset(&header, size) {
        file.seek(SeekFrom::Start(pos as u64)).map_err(|_| IO)?;
        file.write_all(&[0; 4]).map_err(|_| IO)?;
    }
    file.as_file().sync_all().map_err(|_| IO)?;
    progress.check()?;
    Ok(Transfer { file, receipt })
}

// Same conservative rule as packages/server-core/src/dash-duration.js:
// only clear mdhd.duration if the segment index accounts for every byte/tick.
fn dash_offset(b: &[u8], size: u64) -> Option<usize> {
    let word = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
    let tag = |i: usize, t: &[u8]| b.get(i + 4..i + 8) == Some(t);
    let child = |parent: usize, t: &[u8], min: usize| {
        let mut i = parent + 8;
        let end = parent + word(parent)?;
        if end > b.len() {
            return None;
        }
        let mut found = None;
        while i < end {
            let n = word(i)?;
            if n < 8 || i + n > end {
                return None;
            }
            if tag(i, t) {
                if found.is_some() || n < min {
                    return None;
                }
                found = Some(i);
            }
            i += n;
        }
        found
    };
    if !tag(0, b"ftyp") || b.get(8..12) != Some(b"dash") {
        return None;
    }
    let movie = word(0)?;
    if movie < 16 || !tag(movie, b"moov") {
        return None;
    }
    child(movie, b"mvex", 16)?;
    let media = child(child(movie, b"trak", 16)?, b"mdia", 16)?;
    let header = child(media, b"mdhd", 32)?;
    let table = child(child(media, b"minf", 16)?, b"stbl", 16)?;
    if !tag(child(media, b"hdlr", 24)? + 12, b"soun")
        || b[header + 8] != 0
        || word(child(table, b"stts", 16)? + 12)? != 0
    {
        return None;
    }
    let scale = word(header + 20)?;
    let duration = word(header + 24)?;
    let index = movie + word(movie)?;
    if scale == 0
        || duration == 0
        || duration == u32::MAX as usize
        || !tag(index, b"sidx")
        || *b.get(index + 8)? != 0
        || word(index + 16)? != scale
        || word(index + 24)? != 0
    {
        return None;
    }
    let entries = word(index + 28)? & 0xffff;
    let end = index + 32 + 12 * entries;
    if entries == 0 || end != index + word(index)? || !tag(end, b"moof") {
        return None;
    }
    let (mut length, mut ticks) = (end as u64, 0u64);
    for i in (index + 32..end).step_by(12) {
        let n = word(i)?;
        if !(8..0x80000000).contains(&n) {
            return None;
        }
        length += n as u64;
        ticks += word(i + 4)? as u64;
    }
    (length == size && ticks == duration as u64).then_some(header + 24)
}

#[derive(Deserialize)]
struct Signed {
    url: String,
}

fn signed_stream(signed: &str, track: Uuid, yt: &str) -> Result<Url> {
    let url = Url::parse(signed).map_err(|_| INVALID)?;
    if url.origin() != Url::parse(CORTEX).unwrap().origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != format!("/stream/{track}")
        || url.fragment().is_some()
    {
        return Err(INVALID.into());
    }
    let pairs = url.query_pairs().collect::<Vec<_>>();
    if pairs.len() != 3
        || !pairs.iter().any(|(k, v)| k == "yt" && v == yt)
        || !pairs
            .iter()
            .any(|(k, v)| k == "exp" && v.parse::<u64>().is_ok())
        || !pairs.iter().any(|(k, v)| k == "sig" && !v.is_empty())
    {
        return Err(INVALID.into());
    }
    Ok(url)
}

fn signed_download(signed: &str, track: Uuid, yt: &str) -> Result<Url> {
    let mut url = signed_stream(signed, track, yt)?;
    url.set_path(&format!("/download/{track}"));
    Ok(url)
}

impl Session {
    pub(super) fn ticket(
        &self,
        track: impl std::fmt::Display,
        yt: &str,
        base: &str,
    ) -> Option<Url> {
        let track = track.to_string();
        let key = format!("{}:{base}:{track}:{yt}", self.owner);
        if let Some(url) = self.route.cached_ticket(&key) {
            return Some(url);
        }
        let t: serde_json::Value = self
            .cortex("ticket", json!({"track":track,"video":yt}))
            .ok()?;
        self.store_ticket(&track, yt, base, &t)
    }
    fn store_ticket(
        &self,
        track: &str,
        yt: &str,
        base: &str,
        t: &serde_json::Value,
    ) -> Option<Url> {
        let key = format!("{}:{base}:{track}:{yt}", self.owner);
        if t["yt"] != yt {
            return None;
        }
        let sig = t["sig"].as_str().filter(|s| {
            s.len() == 43
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        })?;
        let exp = t["exp"].as_u64()?;
        let url = Url::parse(&format!(
            "{base}/stream/{track}?yt={yt}&exp={exp}&sig={sig}"
        ))
        .ok()?;
        if !track.starts_with("yt:") {
            self.route.save_ticket(key, url.clone());
        }
        Some(url)
    }
    pub(super) fn prime_tickets(&self, tracks: &[Identity]) {
        let base = self.route.direct(&self.api.http).unwrap_or(CORTEX);
        if base != HOME && base != CORTEX {
            return;
        }
        let items: Vec<_> = tracks
            .iter()
            .filter_map(|t| {
                let yt = t.yt.as_deref().filter(|v| valid_video(v))?;
                let key = format!("{}:{base}:{}:{yt}", self.owner, t.id);
                if self.route.cached_ticket(&key).is_some() {
                    return None;
                }
                Some(json!({"track":t.id,"video":yt}))
            })
            .take(3)
            .collect();
        if items.len() < 2 {
            return;
        }
        if let Ok(data) = self.cortex::<serde_json::Value>("tickets", json!({"items":items}))
            && let Some(grants) = data["tickets"]
                .as_array()
                .filter(|g| g.len() == items.len())
        {
            for (item, grant) in items.iter().zip(grants) {
                if let (Some(id), Some(video)) = (item["track"].as_str(), item["video"].as_str()) {
                    self.store_ticket(id, video, base, grant);
                }
            }
        }
    }
    pub fn stream_url(&self, track: &Identity) -> Result<Url> {
        let yt = track
            .yt
            .as_deref()
            .filter(|v| valid_video(v))
            .ok_or(INVALID)?;
        let direct = self.route.direct(&self.api.http);
        if direct.is_none_or(|base| base == HOME)
            && let Some(url) = self.ticket(track.id, yt, direct.unwrap_or(CORTEX))
        {
            return Ok(url);
        }
        if let Some(base) = direct {
            return Url::parse(&format!("{base}/stream/{}?yt={yt}", track.id))
                .map_err(|_| INVALID.into());
        }
        let signed: Signed = self.post(
            "functions/v1/sign-stream",
            json!({"trackId":track.id,"lanBaseUrl":CORTEX}),
        )?;
        signed_stream(&signed.url, track.id, yt)
    }
    pub fn transfer(
        &self,
        track: &Identity,
        dir: &Path,
        keep: bool,
        progress: &Progress,
    ) -> Result<Transfer> {
        let yt = track
            .yt
            .as_deref()
            .filter(|v| valid_video(v))
            .ok_or("La pista no tiene audio en Cortex.")?;
        let get = |mut url: Url| {
            progress.check()?;
            if keep {
                url.query_pairs_mut().append_pair("confirm", "1");
            }
            let response = self
                .api
                .http
                .get(url)
                .timeout(Duration::from_secs(120))
                .send()
                .map_err(|_| "No se pudo contactar con Cortex.")?;
            receive(response, dir, progress)
        };
        let direct = self.route.direct(&self.api.http);
        if direct.is_none_or(|base| base == HOME)
            && let Some(mut url) = self.ticket(track.id, yt, direct.unwrap_or(CORTEX))
        {
            url.set_path(&format!("/download/{}", track.id));
            match get(url) {
                Ok(t) => return Ok(t),
                Err(e) if e == IO => return Err(e),
                Err(_) => progress.check()?,
            }
        } else if let Some(base) = direct {
            let url = Url::parse(&format!("{base}/download/{}?yt={yt}", track.id))
                .map_err(|_| INVALID)?;
            match get(url) {
                Ok(t) => return Ok(t),
                Err(e) if e == IO => return Err(e),
                Err(_) => {}
            }
        }
        progress.check()?;
        let signed: Signed = self.post(
            "functions/v1/sign-stream",
            json!({"trackId":track.id,"lanBaseUrl":CORTEX}),
        )?;
        get(signed_download(&signed.url, track.id, yt)?)
    }

    pub fn confirm_delivery(&self, id: Uuid, receipt: Uuid) -> bool {
        for ms in [0, 600, 1800] {
            std::thread::sleep(Duration::from_millis(ms));
            if self
                .post::<bool>(
                    "rest/v1/rpc/music_confirm",
                    json!({"p_track":id,"p_token":receipt}),
                )
                .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dash_only_repairs_complete_audio_fragments() {
        fn boxed(tag: &[u8; 4], data: Vec<u8>) -> Vec<u8> {
            [
                ((8 + data.len()) as u32).to_be_bytes().as_slice(),
                tag,
                &data,
            ]
            .concat()
        }
        fn words(data: &[u32]) -> Vec<u8> {
            data.iter().flat_map(|x| x.to_be_bytes()).collect()
        }
        let media = boxed(
            b"mdia",
            [
                boxed(b"mdhd", words(&[0, 0, 0, 44100, 88200, 0])),
                boxed(b"hdlr", [vec![0; 8], b"soun".to_vec(), vec![0; 4]].concat()),
                boxed(b"minf", boxed(b"stbl", boxed(b"stts", words(&[0, 0])))),
            ]
            .concat(),
        );
        let mut f = [
            boxed(b"ftyp", b"dash\0\0\0\0".to_vec()),
            boxed(
                b"moov",
                [
                    boxed(b"mvex", boxed(b"trex", vec![])),
                    boxed(b"trak", media),
                ]
                .concat(),
            ),
            boxed(b"sidx", words(&[0, 1, 44100, 0, 0, 1, 18008, 88200, 0])),
            boxed(b"moof", vec![42; 18000]),
        ]
        .concat();
        let n = f.len() as u64;
        let offset = f.windows(4).position(|s| s == b"mdhd").unwrap() + 20;
        assert_eq!(dash_offset(&f[..16384], n), Some(offset));
        assert_eq!(dash_offset(&f[..16384], n - 1), None);
        for i in 0..offset {
            assert_eq!(dash_offset(&f[..i], n), None);
        }
        f[offset..offset + 4].fill(0);
        assert_eq!(dash_offset(&f[..16384], n), None);
    }
    #[test]
    fn signed_origin_and_track_are_fixed() {
        let id = Uuid::new_v4();
        let yt = "demo0000000";
        let url = format!("{CORTEX}/stream/{id}?yt={yt}&exp=123&sig=test");
        assert_eq!(
            signed_download(&url, id, yt).unwrap().path(),
            format!("/download/{id}")
        );
        assert!(signed_download(&url.replace(CORTEX, "https://other.invalid"), id, yt).is_err());
        assert!(signed_download(&url, Uuid::new_v4(), yt).is_err());
        assert!(signed_download(&url, id, "demo0000001").is_err());
        assert!(destination(Path::new("/tmp"), id, "../escape").is_err());
    }
    #[test]
    fn transfer_rejects_partial_wrong_type_and_bad_header() {
        let dir = tempfile::tempdir().unwrap();
        for (status, mime, size, body, ok) in [
            (200, "audio/mp4", 16, "\0\0\0\u{10}ftypM4A test", true),
            (206, "audio/mp4", 16, "\0\0\0\u{10}ftypM4A test", false),
            (200, "text/plain", 16, "\0\0\0\u{10}ftypM4A test", false),
            (200, "audio/mp4", 16, "bad", false),
            (200, "audio/mp4", 12, "not-an-audio", false),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let handle = std::thread::spawn(move || {
                let (mut conn, _) = listener.accept().unwrap();
                let _ = conn.read(&mut [0; 4096]);
                write!(conn,"HTTP/1.1 {status} test\r\nContent-Type: {mime}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}").unwrap();
            });
            let response = super::super::remote::client()
                .unwrap()
                .get(format!("http://{addr}"))
                .send()
                .unwrap();
            assert_eq!(
                receive(response, dir.path(), &Progress::default()).is_ok(),
                ok
            );
            handle.join().unwrap();
            assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        }
    }
}
