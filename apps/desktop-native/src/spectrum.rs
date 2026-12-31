//! A passive PCM observer. The streaming thread never waits for the UI or runs FFTs.
use gst::prelude::*;
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::sync::{Arc, Mutex};

const N: usize = 512;
pub(crate) const BARS: usize = 48;

struct Samples {
    data: [f32; N],
    next: usize,
    fresh: bool,
}
impl Default for Samples {
    fn default() -> Self {
        Self {
            data: [0.; N],
            next: 0,
            fresh: false,
        }
    }
}
impl Samples {
    fn append(&mut self, bytes: &[u8], format: &str, channels: usize) {
        if !(1..=64).contains(&channels) {
            return;
        }
        let width = match format {
            "F32LE" | "S32LE" | "S24_32LE" => 4,
            "S16LE" => 2,
            "S24LE" => 3,
            "F64LE" => 8,
            "U8" => 1,
            _ => return,
        };
        let step = width * channels;
        let frames = bytes.chunks_exact(step);
        let skip = frames.len().saturating_sub(N);
        for frame in frames.skip(skip) {
            let mut mono = 0.;
            for v in frame.chunks_exact(width) {
                mono += match format {
                    "F32LE" => f32::from_le_bytes(v.try_into().unwrap()),
                    "F64LE" => f64::from_le_bytes(v.try_into().unwrap()) as f32,
                    "S16LE" => i16::from_le_bytes(v.try_into().unwrap()) as f32 / 32768.,
                    "S32LE" => i32::from_le_bytes(v.try_into().unwrap()) as f32 / 2147483648.,
                    "S24LE" | "S24_32LE" => {
                        i32::from_le_bytes([0, v[0], v[1], v[2]]) as f32 / 2147483648.
                    }
                    _ => (v[0] as f32 - 128.) / 128.,
                };
            }
            self.data[self.next] = if mono.is_finite() {
                (mono / channels as f32).clamp(-1., 1.)
            } else {
                0.
            };
            self.next = (self.next + 1) % N;
            self.fresh = true;
        }
    }
}

struct Transform {
    fft: Arc<dyn Fft<f32>>,
    window: [f32; N],
    signal: [Complex32; N],
    scratch: Vec<Complex32>,
    ranges: [(usize, usize); BARS],
}
impl Transform {
    fn new() -> Self {
        let fft = FftPlanner::<f32>::new().plan_fft_forward(N);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        let window = std::array::from_fn(|i| {
            0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos()
        });
        let bin = |i: usize| ((N / 2 - 1) as f32).powf(i as f32 / BARS as f32) as usize;
        let ranges = std::array::from_fn(|i| (bin(i), bin(i + 1).max(bin(i) + 1)));
        Self {
            fft,
            scratch,
            window,
            signal: [Complex32::default(); N],
            ranges,
        }
    }
    fn levels(&mut self, samples: &[f32; N]) -> [f32; BARS] {
        for (i, s) in samples.iter().enumerate() {
            self.signal[i] = Complex32::new(s * self.window[i], 0.);
        }
        self.fft
            .process_with_scratch(&mut self.signal, &mut self.scratch);
        self.ranges.map(|(lo, hi)| {
            let power = self.signal[lo..hi]
                .iter()
                .map(|z| z.norm_sqr())
                .sum::<f32>()
                / (hi - lo) as f32;
            let db = 10. * (power / (N as f32 / 4.).powi(2)).max(1e-10).log10();
            ((db + 78.) / 78.).clamp(0., 1.)
        })
    }
}

pub(crate) struct Analyzer {
    pad: gst::Pad,
    probe: Option<gst::PadProbeId>,
    samples: Arc<Mutex<Samples>>,
    transform: Transform,
}
impl Analyzer {
    pub fn attach(pad: gst::Pad) -> Option<Self> {
        let samples = Arc::new(Mutex::new(Samples::default()));
        let out = samples.clone();
        let probe = pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
            if let Some(buf) = info.buffer()
                && let Some(caps) = pad.current_caps()
                && let Some(s) = caps.structure(0)
                && s.get::<&str>("layout").unwrap_or("interleaved") == "interleaved"
                && let Ok(format) = s.get::<&str>("format")
                && let Ok(channels) = s.get::<i32>("channels")
                && let Ok(data) = buf.map_readable()
                && let Ok(mut dst) = out.try_lock()
            {
                dst.append(data.as_slice(), format, channels as usize);
            }
            gst::PadProbeReturn::Ok
        })?;
        Some(Self {
            pad,
            probe: Some(probe),
            samples,
            transform: Transform::new(),
        })
    }
    pub fn levels(&mut self) -> Option<[f32; BARS]> {
        let mut data = self.samples.try_lock().ok()?;
        if !data.fresh {
            return None;
        }
        let mut frame = data.data;
        frame.rotate_left(data.next);
        data.fresh = false;
        drop(data);
        Some(self.transform.levels(&frame))
    }
}
impl Drop for Analyzer {
    fn drop(&mut self) {
        if let Some(id) = self.probe.take() {
            self.pad.remove_probe(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silence_and_stereo_tone_use_different_bands() {
        let mut fft = Transform::new();
        let mut samples = Samples::default();
        assert!(fft.levels(&samples.data).iter().all(|v| *v == 0.));
        for bin in [9, 74] {
            let tone = (0..N)
                .flat_map(|i| {
                    let v = ((std::f32::consts::TAU * i as f32 * bin as f32 / N as f32).sin()
                        * 16000.) as i16;
                    [v, v].into_iter().flat_map(i16::to_le_bytes)
                })
                .collect::<Vec<_>>();
            samples.append(&tone, "S16LE", 2);
            let bands = fft.levels(&samples.data);
            let peak = (0..BARS)
                .max_by(|&a, &b| bands[a].total_cmp(&bands[b]))
                .unwrap();
            let (lo, hi) = fft.ranges[peak];
            assert!((lo..hi).contains(&bin) && bands[peak] > 0.7);
        }
    }
}
