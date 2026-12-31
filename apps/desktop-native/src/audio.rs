//! A single audio-only GStreamer pipeline per active local track.
//! Only the GTK main context receives messages; no widget crosses a streaming thread.
use gst::prelude::*;
use gtk::glib;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub const BANDS: [u32; 6] = [60, 170, 400, 1000, 3500, 10000];
pub const PRESETS: [(&str, [i8; 6]); 7] = [
    ("Plano", [0, 0, 0, 0, 0, 0]),
    ("Graves", [6, 4, 2, 0, -1, 0]),
    ("Voz", [-2, -1, 1, 3, 2, 0]),
    ("Rock", [4, 3, 0, 1, 3, 4]),
    ("Pop", [-1, 2, 4, 4, 2, -1]),
    ("Clásica", [4, 3, 0, 0, 2, 3]),
    ("Electrónica", [5, 3, 0, 1, 3, 5]),
];

#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    pub enabled: bool,
    pub gains: [f64; 6],
    pub fade_seconds: u32,
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let file = glib::KeyFile::new();
        if file.load_from_file(path, glib::KeyFileFlags::NONE).is_err() {
            return Self::default();
        }
        Self {
            enabled: file.boolean("Audio", "equalizer").unwrap_or(false),
            fade_seconds: file.integer("Audio", "fade").unwrap_or(0).clamp(0, 8) as u32,
            gains: BANDS.map(|hz| {
                file.double("Audio", &format!("hz{hz}"))
                    .ok()
                    .filter(|v| v.is_finite())
                    .unwrap_or_default()
                    .clamp(-12., 12.)
            }),
        }
    }

    pub fn save(self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = glib::KeyFile::new();
        file.set_boolean("Audio", "equalizer", self.enabled);
        file.set_integer("Audio", "fade", self.fade_seconds as i32);
        for (freq, db) in BANDS.into_iter().zip(self.gains) {
            file.set_double("Audio", &format!("hz{freq}"), db);
        }
        file.save_to_file(path)?;
        Ok(())
    }

    pub fn preset(&mut self, index: usize) {
        if let Some((_, gains)) = PRESETS.get(index) {
            self.gains = gains.map(f64::from);
        }
    }

    fn gain(&self, band: usize) -> f64 {
        if self.enabled {
            self.gains[band].clamp(-12., 12.)
        } else {
            0.
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileTrack {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
}

pub const EXTENSIONS: &[&str] = &[
    "m4a", "mp4", "aac", "flac", "mp3", "ogg", "oga", "opus", "wav", "webm", "mka",
];

impl FileTrack {
    pub fn read(path: &Path) -> Result<Self, String> {
        use lofty::{config::ParseOptions, prelude::*, probe::Probe};
        let path = path
            .canonicalize()
            .map_err(|_| "No se pudo acceder al archivo")?;
        if !path.is_file()
            || !path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)))
        {
            return Err("Selecciona un archivo de audio local compatible".into());
        }
        let fallback = path.file_stem().unwrap_or_default().to_string_lossy();
        let mut track = Self {
            title: fallback.into_owned(),
            artist: "Artista desconocido".into(),
            album: "Sin álbum".into(),
            duration_ms: 0,
            path,
        };
        // A missing tag parser (e.g. WebM) must not prevent GStreamer decoding.
        if let Ok(probe) = Probe::open(&track.path)
            && let Ok(file) = probe
                .options(ParseOptions::new().read_cover_art(false))
                .read()
        {
            track.duration_ms = file.properties().duration().as_millis() as u64;
            if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
                for (field, value) in [
                    (&mut track.title, tag.title()),
                    (&mut track.artist, tag.artist()),
                    (&mut track.album, tag.album()),
                ] {
                    if let Some(value) = value {
                        let clean: String = value
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(256)
                            .collect();
                        if !clean.trim().is_empty() {
                            *field = clean.trim().into();
                        }
                    }
                }
            }
        }
        Ok(track)
    }
}

pub fn init() -> Result<(), String> {
    static INITIALIZED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    INITIALIZED.get_or_init(initialize).clone()
}

fn initialize() -> Result<(), String> {
    gst::init().map_err(|e| e.to_string())?;
    // Optional private plugins must match the installed GStreamer version.
    let (a, b, c, _) = gst::version();
    let dir = glib::user_data_dir().join(format!("ritmiq-native/gstreamer-1.0/{a}.{b}.{c}"));
    if dir.is_dir() {
        gst::Registry::get().scan_path(dir);
    }
    Ok(())
}

pub enum Event {
    Ready,
    End,
    Failed(String),
}

pub struct Engine {
    pipeline: gst::Element,
    output: gst::Element,
    equalizer: Option<gst::ChildProxy>,
    _watch: gst::bus::BusWatchGuard,
}

impl Engine {
    fn sink() -> Result<gst::Element, String> {
        init()?;
        gst::ElementFactory::make("pipewiresink")
            .property("client-name", "Ritmiq Native")
            .property("enable-last-sample", false)
            .build()
            .map_err(|_| "Falta el complemento GStreamer de PipeWire".into())
    }

    pub fn open(path: &Path, on_event: impl Fn(Event) + 'static) -> Result<Self, String> {
        Self::with_sink(path, &Self::sink()?, on_event)
    }

    pub(crate) fn supports_http() -> bool {
        init().is_ok() && gst::ElementFactory::find("souphttpsrc").is_some()
    }

    pub(crate) fn stream(
        url: &reqwest::Url,
        on_event: impl Fn(Event) + 'static,
    ) -> Result<Self, String> {
        Self::play_uri(url.as_str(), &Self::sink()?, on_event)
    }

    fn with_sink(
        path: &Path,
        sink: &gst::Element,
        on_event: impl Fn(Event) + 'static,
    ) -> Result<Self, String> {
        if !path.is_absolute() || !path.is_file() {
            return Err("Archivo local no disponible".into());
        }
        let uri = glib::filename_to_uri(path, None).map_err(|e| e.to_string())?;
        Self::play_uri(&uri, sink, on_event)
    }
    pub(crate) fn play_uri(
        uri: &str,
        sink: &gst::Element,
        on_event: impl Fn(Event) + 'static,
    ) -> Result<Self, String> {
        let remote = uri.starts_with("https://") || uri.starts_with("http://");
        let pipeline = gst::ElementFactory::make("playbin3")
            .property_from_str("flags", "audio+soft-volume")
            .property("audio-sink", sink)
            .property("uri", uri)
            .build()
            .map_err(|_| "Falta playbin3 de GStreamer")?;
        if remote {
            pipeline.connect("source-setup", false, |args| {
                let source = args[1].get::<gst::Element>().ok()?;
                if source.has_property("automatic-redirect") {
                    source.set_property("automatic-redirect", false);
                }
                if source.factory().is_some_and(|f| f.name() == "souphttpsrc") {
                    source.set_property("timeout", 10u32);
                    source.set_property("retries", 1i32);
                }
                None
            });
        }
        let equalizer = if let Ok(filter) = gst::ElementFactory::make("equalizer-nbands")
            .property("num-bands", 6u32)
            .build()
        {
            let proxy = filter
                .clone()
                .dynamic_cast::<gst::ChildProxy>()
                .map_err(|_| "Ecualizador incompatible")?;
            for (i, freq) in BANDS.into_iter().enumerate() {
                let band = proxy
                    .child_by_index(i as u32)
                    .ok_or("Falta una banda del ecualizador")?;
                band.set_property_from_str(
                    "type",
                    match i {
                        0 => "low-shelf",
                        5 => "high-shelf",
                        _ => "peak",
                    },
                );
                band.set_property("freq", freq as f64);
                band.set_property("bandwidth", freq as f64);
            }
            pipeline.set_property("audio-filter", &filter);
            Some(proxy)
        } else {
            None
        };
        let bus = pipeline.bus().ok_or("GStreamer sin bus")?;
        let watch = bus
            .add_watch_local(move |_, msg| {
                use gst::MessageView;
                match msg.view() {
                    MessageView::Eos(_) => on_event(Event::End),
                    MessageView::Error(_) if remote => {
                        on_event(Event::Failed("Se interrumpió el audio de Cortex.".into()))
                    }
                    MessageView::Error(err) => {
                        on_event(Event::Failed(err.error().message().to_owned()))
                    }
                    MessageView::AsyncDone(_) | MessageView::DurationChanged(_) => {
                        on_event(Event::Ready)
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            pipeline,
            output: sink.clone(),
            equalizer,
            _watch: watch,
        })
    }

    pub(crate) fn observe_source(&self, start: impl Fn(&gst::Pad) + Send + Sync + 'static) {
        self.pipeline.connect("source-setup", false, move |args| {
            let source = args[1].get::<gst::Element>().ok()?;
            if source.factory().is_some_and(|f| f.name() == "souphttpsrc") {
                start(&source.static_pad("src")?);
            }
            None
        });
    }
    pub fn set_playing(&self, playing: bool) -> Result<(), String> {
        self.pipeline
            .set_state(if playing {
                gst::State::Playing
            } else {
                gst::State::Paused
            })
            .map(|_| ())
            .map_err(|_| "No se pudo cambiar el estado de reproducción".into())
    }
    // First decoded buffer at the sink, including source resolution. This is
    // independent of the UI polling interval and excludes hardware latency.
    pub(crate) fn first_buffer(&self, ready: impl Fn() + Send + Sync + 'static) {
        if let Some(pad) = self.output.static_pad("sink") {
            pad.add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                ready();
                gst::PadProbeReturn::Remove
            });
        }
    }
    pub(crate) fn analyzer(&self) -> Option<crate::spectrum::Analyzer> {
        crate::spectrum::Analyzer::attach(self.output.static_pad("sink")?)
    }
    pub fn position(&self) -> Option<u64> {
        self.pipeline
            .query_position::<gst::ClockTime>()
            .map(|t| t.mseconds())
    }
    pub fn duration(&self) -> Option<u64> {
        self.pipeline
            .query_duration::<gst::ClockTime>()
            .map(|t| t.mseconds())
            .filter(|&t| t > 0)
    }
    pub fn seek(&self, ms: u64) -> Result<(), String> {
        let pos = gst::ClockTime::try_from(Duration::from_millis(ms))
            .map_err(|_| "Posición fuera de rango")?;
        self.pipeline
            .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, pos)
            .map_err(|_| "Este archivo todavía no permite avanzar".into())
    }
    pub fn volume(&self, level: f64) {
        self.pipeline.set_property("volume", level.clamp(0., 1.));
    }
    pub fn apply_eq(&self, settings: Settings) {
        if let Some(eq) = &self.equalizer {
            for i in 0..6 {
                eq.set_child_property(&format!("band{i}::gain"), settings.gain(i));
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        rc::Rc,
        sync::{Arc, Mutex},
        time::Instant,
    };

    #[test]
    #[ignore = "Requires souphttpsrc and wavparse"]
    fn progressive_http_starts_before_eof() {
        use std::{
            io::{Read, Write},
            time::Duration,
        };
        assert!(Engine::supports_http());
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let uri = format!("http://{}/stream/test", server.local_addr().unwrap());
        let (end, done) = std::sync::mpsc::channel();
        let task = std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            let mut request = [0; 4096];
            let n = client.read(&mut request).unwrap();
            assert!(request[..n].starts_with(b"GET /stream/test"));
            let len = 960_000u32;
            write!(client,"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",len+44).unwrap();
            client.write_all(b"RIFF").unwrap();
            client.write_all(&(len + 36).to_le_bytes()).unwrap();
            client.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0").unwrap();
            client.write_all(&48000u32.to_le_bytes()).unwrap();
            client.write_all(&96000u32.to_le_bytes()).unwrap();
            client.write_all(b"\x02\0\x10\0data").unwrap();
            client.write_all(&len.to_le_bytes()).unwrap();
            client.write_all(&vec![0; 240_000]).unwrap();
            done.recv_timeout(Duration::from_secs(8)).unwrap();
        });
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .unwrap();
        let engine = Engine::play_uri(&uri, &sink, |_| {}).unwrap();
        let start = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        engine.first_buffer(move || {
            let _ = tx.send(start.elapsed());
        });
        engine.set_playing(true).unwrap();
        println!(
            "Primer PCM: {:?}",
            rx.recv_timeout(Duration::from_secs(4)).unwrap()
        );
        assert_eq!(
            engine.pipeline.state(gst::ClockTime::from_seconds(4)).1,
            gst::State::Playing
        );
        std::thread::sleep(Duration::from_millis(200));
        assert!(engine.position().unwrap_or_default() > 0);
        end.send(()).unwrap();
        task.join().unwrap();
    }

    #[test]
    fn settings_round_trip() {
        let (fd, path) = glib::file_open_tmp(Some("ritmiq-XXXXXX.ini")).unwrap();
        drop(fd);
        let mut cfg = Settings {
            enabled: true,
            fade_seconds: 12,
            ..Default::default()
        };
        cfg.preset(6);
        cfg.save(&path).unwrap();
        let read = Settings::load(&path);
        assert!(read.enabled);
        assert_eq!(read.gains, cfg.gains);
        assert_eq!(read.fade_seconds, 8);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn eq_limits_and_bypass() {
        let mut settings = Settings::default();
        settings.preset(1);
        assert_eq!(settings.gain(0), 0.);
        settings.enabled = true;
        assert_eq!(settings.gain(0), 6.);
        settings.gains[2] = 90.;
        assert_eq!(settings.gain(2), 12.);
        settings.preset(0);
        assert_eq!(settings.gains, [0.; 6]);
    }

    // Generate a single calibration frequency, decode the WAV into a fake
    // sink, and measure samples *after* EQ and software gain.
    #[test]
    fn decode_seek_pause_and_measure_audio() {
        init().unwrap();
        let (fd, path) = glib::file_open_tmp(Some("ritmiq-XXXXXX.wav")).unwrap();
        let mut file = std::fs::File::from(fd);
        {
            use std::io::Write;
            let bytes = 48_000u32 * 2;
            file.write_all(b"RIFF").unwrap();
            file.write_all(&(36 + bytes).to_le_bytes()).unwrap();
            file.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0").unwrap();
            file.write_all(&48_000u32.to_le_bytes()).unwrap();
            file.write_all(&bytes.to_le_bytes()).unwrap();
            file.write_all(b"\x02\0\x10\0data").unwrap();
            file.write_all(&bytes.to_le_bytes()).unwrap();
            let data: Vec<_> = (0..48000)
                .flat_map(|i| {
                    let sample = (f64::from(i) * std::f64::consts::TAU / 48.).sin() * 4000.;
                    (sample.round() as i16).to_le_bytes()
                })
                .collect();
            file.write_all(&data).unwrap();
        }
        drop(file);
        let track = FileTrack::read(&path).unwrap();
        assert_eq!(track.duration_ms, 1000);
        let measure = |gain: f64, volume: f64| {
            let sink = gst::parse::bin_from_description(
                "audioconvert ! audio/x-raw,format=F32LE ! fakesink name=meter sync=true",
                true,
            )
            .unwrap();
            let peak = Arc::new(Mutex::new(0.0f32));
            let result = peak.clone();
            sink.by_name("meter")
                .unwrap()
                .static_pad("sink")
                .unwrap()
                .add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                    if let Some(buf) = info.buffer()
                        && let Ok(map) = buf.map_readable()
                    {
                        let v = map
                            .as_slice()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|&c| f32::from_le_bytes(c).abs())
                            .fold(0., f32::max);
                        let mut max = result.lock().unwrap();
                        *max = (*max).max(v);
                    }
                    gst::PadProbeReturn::Ok
                });
            let end = Rc::new(Cell::new(false));
            let done = end.clone();
            let engine = Engine::with_sink(&path, sink.upcast_ref(), move |event| match event {
                Event::End => done.set(true),
                Event::Failed(msg) => eprintln!("Audio: {msg}"),
                _ => {}
            })
            .unwrap();
            assert!(engine.equalizer.is_some(), "Se requiere gst-plugins-good");
            let mut cfg = Settings {
                enabled: true,
                ..Default::default()
            };
            cfg.gains[3] = gain;
            engine.apply_eq(cfg);
            engine.volume(volume);
            engine.set_playing(false).unwrap();
            assert_eq!(
                engine.pipeline.state(gst::ClockTime::from_seconds(3)).1,
                gst::State::Paused
            );
            assert_eq!(engine.duration(), Some(1000));
            engine.seek(650).unwrap();
            engine
                .pipeline
                .state(gst::ClockTime::from_seconds(3))
                .0
                .unwrap();
            assert!(engine.position().unwrap().abs_diff(650) < 10);
            engine.set_playing(true).unwrap();
            let until = Instant::now() + Duration::from_secs(4);
            while !end.get() && Instant::now() < until {
                glib::MainContext::default().iteration(false);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(end.get());
            *peak.lock().unwrap()
        };
        let dry = measure(0., 1.);
        let half = measure(0., 0.5);
        let eq = measure(6., 1.);
        let silence = measure(0., 0.);
        std::fs::remove_file(path).unwrap();
        println!("Picos PCM: {dry}, {half}, {eq}, {silence}");
        assert!((0.11..0.13).contains(&dry));
        assert!((half / dry - 0.5).abs() < 0.02);
        assert!(eq > 1.8 * dry && eq < 2.1 * dry);
        assert_eq!(silence, 0.);
    }
}
