//! Decode an explicitly selected local file into 100 ms observations.
//! The PCM never leaves this worker and no source file is modified.
use super::*;
use gst::prelude::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Probe {
    count: usize,
    power: f64,
    crosses: usize,
    positive: bool,
    frames: Vec<(f64, usize)>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Analysis {
    ticks: usize,
    leading: usize,
    trailing: usize,
    pauses: usize,
    voice_like: bool,
    noise_like: bool,
}

impl Probe {
    fn push(&mut self, sample: i16) {
        if self.frames.len() >= 36_000 {
            return;
        }
        let x = f64::from(sample) / 32768.;
        self.power += x * x;
        if self.positive != (x >= 0.) {
            self.crosses += 1;
        }
        self.positive = x >= 0.;
        self.count += 1;
        if self.count == 800 {
            self.frames.push(((self.power / 800.).sqrt(), self.crosses));
            self.power = 0.;
            self.crosses = 0;
            self.count = 0;
        }
    }
    fn summarize(&self) -> Option<Analysis> {
        let ticks = self.frames.len();
        if ticks == 0 || ticks >= 36_000 {
            return None;
        }
        let quiet = |frame: &&(f64, usize)| frame.0 < 0.0032;
        let leading = self.frames.iter().take_while(quiet).count();
        let trailing = self
            .frames
            .iter()
            .rev()
            .take_while(quiet)
            .count()
            .min(ticks - leading);
        let active = &self.frames[leading..ticks - trailing];
        let pauses = active
            .split(|v| v.0 >= 0.0032)
            .filter(|run| run.len() >= 20)
            .count();
        let intro = &active[..active.len().min(120)];
        let bursts = intro
            .split(|v| v.0 < 0.008)
            .filter(|part| {
                (2..=18).contains(&part.len()) && part.iter().any(|v| (15..=160).contains(&v.1))
            })
            .count();
        let noise = active
            .iter()
            .rev()
            .take(80)
            .filter(|(rms, zc)| *rms > 0.02 && *zc > 260)
            .count();
        Some(Analysis {
            ticks,
            leading,
            trailing,
            pauses,
            voice_like: bursts >= 4,
            noise_like: noise >= 30,
        })
    }
}
fn analyze(path: &Path) -> Option<Analysis> {
    if !path.is_absolute() || !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    crate::audio::init().ok()?;
    let uri = glib::filename_to_uri(path, None).ok()?;
    let sink=gst::parse::bin_from_description("audioconvert ! audioresample ! audio/x-raw,format=S16LE,channels=1,rate=8000 ! fakesink name=measure sync=false",true).ok()?;
    let probe = Arc::new(Mutex::new(Probe::default()));
    let meter = probe.clone();
    sink.by_name("measure")?.static_pad("sink")?.add_probe(
        gst::PadProbeType::BUFFER,
        move |_, data| {
            if let Some(buf) = data.buffer()
                && let Ok(map) = buf.map_readable()
                && let Ok(mut p) = meter.lock()
            {
                for sample in map.as_slice().as_chunks::<2>().0 {
                    p.push(i16::from_le_bytes(*sample));
                }
            }
            gst::PadProbeReturn::Ok
        },
    )?;
    let player = gst::ElementFactory::make("playbin3")
        .property("uri", uri.as_str())
        .property_from_str("flags", "audio")
        .property("audio-sink", &sink)
        .build()
        .ok()?;
    let bus = player.bus()?;
    let start = Instant::now();
    let done = player.set_state(gst::State::Playing).is_ok()
        && loop {
            if let Some(msg) = bus.timed_pop_filtered(
                gst::ClockTime::from_mseconds(250),
                &[gst::MessageType::Eos, gst::MessageType::Error],
            ) {
                break matches!(msg.view(), gst::MessageView::Eos(_));
            }
            if start.elapsed() > Duration::from_secs(30)
                || probe.lock().is_ok_and(|s| s.frames.len() >= 36_000)
            {
                break false;
            }
        };
    let _ = player.set_state(gst::State::Null);
    if !done {
        return None;
    }
    probe.lock().ok()?.summarize()
}

impl Shell {
    pub(super) fn inspect_local(self: &Rc<Self>, id: usize, reference: Option<u64>) {
        let Some(path) = self.catalog.borrow().media[id].path.clone() else {
            return;
        };
        let Some((win, body)) = self.form_window("Análisis local de audio") else {
            return;
        };
        body.append(&text(
            &self.catalog.borrow().media[id].title,
            "section-title",
        ));
        let status = label("Analizando el archivo en este equipo…", "secondary");
        status.set_wrap(true);
        status.set_max_width_chars(46);
        body.append(&status);
        community::note(
            &body,
            "Las señales de voz o ruido son estimaciones. El análisis no recorta la pista ni envía audio.",
        );
        win.present();
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        let key = format!("audio-check-v1:{}:{id}", self.owner());
        let cached = self.option_value(&key);
        glib::spawn_future_local(async move {
            let result = gtk::gio::spawn_blocking(move || {
                let file = path.metadata().ok()?;
                let stamp = (
                    file.len(),
                    file.modified()
                        .ok()?
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_nanos() as u64,
                );
                if let Some((prior, analysis)) =
                    cached.and_then(|s| serde_json::from_str::<((u64, u64), Analysis)>(&s).ok())
                    && prior == stamp
                {
                    return Some((stamp, analysis));
                }
                Some((stamp, analyze(&path)?))
            })
            .await;
            let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) else {
                return;
            };
            let Ok(Some((stamp, a))) = result else {
                status.set_label("No se pudo analizar el archivo o se superó el límite de tiempo.");
                return;
            };
            if let Ok(data) = serde_json::to_string(&(stamp, &a)) {
                s.save_option(&key, &data);
            }
            let mut lines = vec![
                format!("Duración medida: {:.1} s", a.ticks as f64 / 10.),
                format!(
                    "Silencio inicial: {:.1} s · Final: {:.1} s",
                    a.leading as f64 / 10.,
                    a.trailing as f64 / 10.
                ),
                format!("Pausas interiores de 2 s o más: {}", a.pauses),
            ];
            if let Some(seconds) = reference {
                lines.push(format!(
                    "Diferencia con el catálogo: {:+.1} s",
                    a.ticks as f64 / 10. - seconds as f64
                ));
            }
            if a.voice_like {
                lines.push("Inicio entrecortado compatible con voz.".into());
            }
            if a.noise_like {
                lines.push("Ruido intenso al final, posiblemente público o aplausos.".into());
            }
            status.set_label(&lines.join("\n"));
        });
    }
}

#[test]
fn synthetic_edges_and_breaks() {
    let mut p = Probe::default();
    for (n, sound) in [
        (31, false),
        (20, true),
        (22, false),
        (30, true),
        (42, false),
    ] {
        for i in 0..n * 800 {
            p.push(if sound {
                if i % 20 < 10 { 6000 } else { -6000 }
            } else {
                0
            });
        }
    }
    let data = p.summarize().unwrap();
    assert_eq!((data.leading, data.trailing, data.pauses), (31, 42, 1));
    assert!(!data.voice_like && !data.noise_like);
}

#[test]
#[ignore = "Requires GStreamer wavparse"]
fn measure_local_wave() {
    use std::io::Write;
    let mut wav = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
    let bytes = 8 * 8000 * 2u32;
    wav.write_all(b"RIFF").unwrap();
    wav.write_all(&(36 + bytes).to_le_bytes()).unwrap();
    wav.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0").unwrap();
    wav.write_all(&8000u32.to_le_bytes()).unwrap();
    wav.write_all(&16000u32.to_le_bytes()).unwrap();
    wav.write_all(b"\x02\0\x10\0data").unwrap();
    wav.write_all(&bytes.to_le_bytes()).unwrap();
    let data: Vec<_> = (0..64000)
        .flat_map(|i| {
            if (16000..40000).contains(&i) {
                if i % 20 < 10 { 6000i16 } else { -6000i16 }
            } else {
                0i16
            }
            .to_le_bytes()
        })
        .collect();
    wav.write_all(&data).unwrap();
    let a = analyze(wav.path()).unwrap();
    assert_eq!((a.ticks, a.leading, a.trailing), (80, 20, 30));
}
