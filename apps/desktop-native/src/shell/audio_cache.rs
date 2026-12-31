//! Temporary copies of completed library streams. No receipt or library mutation.
use super::{store::private_dir, sync::valid_video};
use gst::prelude::*;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use uuid::Uuid;

const LIMIT: u64 = 5 * 1024 * 1024 * 1024;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(7 * 86400);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static WRITE: Mutex<()> = Mutex::new(());

pub(super) fn dir(owner: Uuid) -> PathBuf {
    gtk::glib::user_cache_dir()
        .join("ritmiq-native/replay")
        .join(owner.to_string())
}
pub(super) fn key(owner: Uuid, track: Uuid, yt: &str) -> Option<PathBuf> {
    valid_video(yt).then(|| dir(owner).join(format!("{track}-{yt}.m4a")))
}
fn valid_header(bytes: &[u8], size: u64) -> bool {
    bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && (12..=size).contains(&u64::from(u32::from_be_bytes(
            bytes[..4].try_into().unwrap(),
        )))
}
pub(super) fn hit(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    if !meta.is_file()
        || !(12..=MAX_FILE).contains(&meta.len())
        || meta
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_none_or(|age| age >= MAX_AGE)
    {
        return false;
    }
    let mut header = [0; 12];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_ok()
        && valid_header(&header, meta.len())
}
fn sweep(dir: &Path, limit: u64) -> u64 {
    let mut entries = vec![];
    for file in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = file.path();
        if path.extension().is_none_or(|s| s != "m4a") {
            continue;
        }
        if let Ok(meta) = path.symlink_metadata()
            && meta.is_file()
            && let Ok(at) = meta.modified()
        {
            entries.push((at, meta.len(), path));
        }
    }
    entries.sort_unstable_by_key(|e| std::cmp::Reverse(e.0));
    let mut bytes = 0;
    for (at, size, path) in entries {
        if (at.elapsed().is_err()
            || at.elapsed().is_ok_and(|age| age >= MAX_AGE)
            || bytes + size > limit)
            && fs::remove_file(path).is_ok()
        {
            continue;
        }
        bytes += size;
    }
    bytes
}
pub(super) fn manage(owner: Uuid, clear: bool) -> u64 {
    let Ok(_lock) = WRITE.lock() else { return 0 };
    if clear {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    sweep(&dir(owner), if clear { 0 } else { LIMIT })
}
fn writer(path: PathBuf, size: u64, input: mpsc::Receiver<Vec<u8>>, revision: u64) -> Option<()> {
    let parent = path.parent()?;
    private_dir(parent).ok()?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).ok()?;
    let mut count = 0;
    for chunk in input {
        count += chunk.len() as u64;
        if count > size {
            return None;
        }
        tmp.write_all(&chunk).ok()?;
        if count == size {
            break;
        }
    }
    if count != size {
        return None;
    }
    tmp.flush().ok()?;
    let mut header = [0; 12];
    fs::File::open(tmp.path())
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    if !valid_header(&header, size) {
        return None;
    }
    let _lock = WRITE.lock().ok()?;
    if revision != GENERATION.load(Ordering::Relaxed) {
        return None;
    }
    tmp.persist(&path).ok()?;
    sweep(parent, LIMIT);
    Some(())
}

// A slow disk or a seek invalidates this copy, never the active playback.
pub(super) fn capture(engine: &crate::audio::Engine, path: PathBuf) {
    let revision = GENERATION.load(Ordering::Relaxed);
    engine.observe_source(move |pad| {
        let path = path.clone();
        let state = Mutex::new((None, 0u64, 0u64));
        pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
            let Ok(mut state) = state.try_lock() else {
                return gst::PadProbeReturn::Remove;
            };
            let (channel, count, size) = &mut *state;
            let Some(buf) = info.buffer() else {
                return gst::PadProbeReturn::Ok;
            };
            if buf.offset() != *count {
                return gst::PadProbeReturn::Remove;
            }
            if channel.is_none() {
                let Some(length) = pad.query_duration::<gst::format::Bytes>() else {
                    return gst::PadProbeReturn::Remove;
                };
                *size = *length;
                let expected = *size;
                if !(12..=MAX_FILE).contains(&expected) {
                    return gst::PadProbeReturn::Remove;
                }
                let (send, recv) = mpsc::sync_channel(64);
                let target = path.clone();
                if std::thread::Builder::new()
                    .name("replay-cache".into())
                    .spawn(move || writer(target, expected, recv, revision))
                    .is_err()
                {
                    return gst::PadProbeReturn::Remove;
                }
                *channel = Some(send);
            }
            let Ok(bytes) = buf.map_readable() else {
                return gst::PadProbeReturn::Remove;
            };
            *count += bytes.len() as u64;
            if *count > *size
                || channel
                    .as_ref()
                    .unwrap()
                    .try_send(bytes.as_slice().to_vec())
                    .is_err()
                || *count == *size
            {
                return gst::PadProbeReturn::Remove;
            }
            gst::PadProbeReturn::Ok
        });
    });
}

#[test]
fn complete_only_scoped_cache() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("demo.m4a");
    let data = b"\x00\x00\x00\x10ftypM4A test";
    let run = |n, rev| {
        let (s, r) = mpsc::channel();
        s.send(data[..n].to_vec()).unwrap();
        drop(s);
        writer(path.clone(), data.len() as u64, r, rev)
    };
    let rev = GENERATION.load(Ordering::Relaxed);
    assert!(run(5, rev).is_none());
    assert!(run(data.len(), rev + 1).is_none());
    assert!(!path.exists());
    assert!(run(data.len(), rev).is_some());
    assert!(hit(&path));
    assert_eq!(sweep(folder.path(), 0), 0);
    assert!(!path.exists());
    let owner = Uuid::new_v4();
    assert_ne!(
        key(owner, owner, "abcdefghijk"),
        key(Uuid::new_v4(), owner, "abcdefghijk")
    );
    assert!(key(owner, owner, "../unsafe").is_none());
}

#[test]
#[ignore = "Requires souphttpsrc, AAC and ffmpeg"]
fn http_cache_one_request() {
    use crate::audio::{Engine, init};
    use std::{net::TcpListener, process::Command, time::Instant};
    init().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("silence.m4a");
    let cache = dir.path().join("stored.m4a");
    assert!(
        Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "anullsrc",
                "-t",
                "2",
                "-c:a",
                "aac",
                "-movflags",
                "+faststart"
            ])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let bytes = fs::read(&file).unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/stream/test", server.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        let mut req = [0; 4096];
        let _ = client.read(&mut req).unwrap();
        write!(client,"HTTP/1.1 200 OK\r\nContent-Type: audio/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
        client.write_all(&bytes).unwrap();
    });
    let sink = gst::ElementFactory::make("fakesink").build().unwrap();
    let player = Engine::play_uri(&url, &sink, |_| {}).unwrap();
    capture(&player, cache.clone());
    let start = Instant::now();
    let (tx, rx) = mpsc::channel();
    player.first_buffer(move || {
        let _ = tx.send(start.elapsed());
    });
    player.set_playing(true).unwrap();
    println!(
        "Primer PCM desde HTTP: {:?}",
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    );
    handle.join().unwrap();
    drop(player);
    let start = Instant::now();
    assert!(hit(&cache));
    assert_eq!(fs::read(&cache).unwrap(), fs::read(&file).unwrap());
    println!("Copia local verificada: {:?}", start.elapsed());
}
