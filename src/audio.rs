//! Media sound: track decoded by ffmpeg (stereo, float, at the sound card's sample rate),
//! played by cpal (WASAPI on Windows) and synced to the image.

use crate::movie;
use parking_lot::Mutex;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Sound track info of a file (ffprobe).
#[derive(Clone, Debug, Default)]
pub struct AudioInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub layout: String,
    pub bit_rate: u64,
    pub duration: f64,
    /// read by ffprobe, not shown yet
    #[allow(dead_code)]
    pub sample_fmt: String,
}

/// Decoded track: interleaved stereo, float, at `rate` Hz.
pub struct Track {
    pub rate: u32,
    pub data: Vec<f32>,
}

/// Sound info of a track described by ffprobe (JSON).
pub fn from_stream(s: &serde_json::Value) -> Option<AudioInfo> {
    let gs = |k: &str| s[k].as_str().unwrap_or("").to_string();
    Some(AudioInfo {
        codec: gs("codec_name"),
        sample_rate: gs("sample_rate").parse().unwrap_or(0),
        channels: s["channels"].as_u64().unwrap_or(0) as u32,
        layout: gs("channel_layout"),
        bit_rate: gs("bit_rate").parse().unwrap_or(0),
        duration: gs("duration").parse().unwrap_or(0.0),
        sample_fmt: gs("sample_fmt"),
    })
}

/// Decodes the whole sound track as float stereo at `rate` Hz.
///
/// `duration` (seconds, 0 if unknown) sizes the buffer up front: the samples are converted as
/// they arrive, so the track is held once in memory (no raw byte copy, no doubling growth).
/// Setting `cancel` kills ffmpeg and returns an error (media replaced while decoding).
pub fn decode(path: &Path, rate: u32, duration: f64, cancel: &AtomicBool) -> Result<Track, String> {
    let mut child = movie::command_pub("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-vn", "-map", "0:a:0", "-ac", "2", "-ar", &rate.to_string(), "-f", "f32le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let out = child.stdout.take().unwrap();
    let res = read_samples(out, expected_samples(duration, rate), cancel);
    if res.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let data = res?;
    if data.is_empty() {
        return Err("aucun son".into());
    }
    Ok(Track { rate, data })
}

/// Interleaved stereo samples expected for `duration` seconds (a little margin, capped).
fn expected_samples(duration: f64, rate: u32) -> usize {
    if duration.is_nan() || duration <= 0.0 {
        return 0;
    }
    // 4 h at most: a wrong duration must not reserve absurd memory
    let secs = duration.min(4.0 * 3600.0) + 1.0;
    (secs * rate as f64 * 2.0) as usize
}

/// Reads little-endian f32 samples until the end of `r`; stops with an error if `cancel` is set.
fn read_samples(mut r: impl Read, expected: usize, cancel: &AtomicBool) -> Result<Vec<f32>, String> {
    let mut data: Vec<f32> = Vec::new();
    data.try_reserve_exact(expected).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1 << 16];
    // bytes of a sample split between two reads
    let mut held = 0usize;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("annulé".into());
        }
        let n = match r.read(&mut buf[held..]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        };
        let avail = held + n;
        let whole = avail / 4 * 4;
        if data.len() + whole / 4 > data.capacity() {
            // duration unknown or underestimated: grow in steps, failing cleanly if memory runs out
            let more = (whole / 4).max(data.capacity() / 4);
            data.try_reserve(more).map_err(|e| e.to_string())?;
        }
        data.extend(buf[..whole].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)));
        buf.copy_within(whole..avail, 0);
        held = avail - whole;
    }
    // only a large overestimate is worth a reallocation (it copies the track)
    if data.capacity() > data.len() + data.len() / 8 + (1 << 16) {
        data.shrink_to_fit();
    }
    Ok(data)
}

struct State {
    track: Option<Arc<Track>>,
    /// playback position, in stereo samples
    pos: f64,
    playing: bool,
    volume: f32,
}

/// Sound output: a thread keeps the cpal stream; the interface drives the shared state.
pub struct Audio {
    state: Arc<Mutex<State>>,
    /// sound card sample rate (tracks are decoded at this rate)
    pub rate: u32,
    /// sound card available
    pub ok: bool,
    /// sound card name, not shown yet
    #[allow(dead_code)]
    pub device: String,
}

impl Audio {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(State { track: None, pos: 0.0, playing: false, volume: 1.0 }));
        let (rate, ok, device) = start_output(state.clone());
        Audio { state, rate, ok, device }
    }

    pub fn set_track(&self, t: Option<Arc<Track>>) {
        let mut s = self.state.lock();
        let same = match (&s.track, &t) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            s.track = t;
            s.playing = false;
        }
    }

    /// Plays from `secs`; only resyncs the position if the gap with the sound exceeds `tol` seconds.
    pub fn play_at(&self, secs: f64, tol: f64) {
        let mut s = self.state.lock();
        let Some(t) = &s.track else { return };
        let target = secs.max(0.0) * t.rate as f64;
        if !s.playing || ((s.pos - target) / t.rate as f64).abs() > tol {
            s.pos = target;
        }
        s.playing = true;
    }

    pub fn pause(&self) {
        self.state.lock().playing = false;
    }

    pub fn set_volume(&self, v: f32) {
        self.state.lock().volume = v.clamp(0.0, 1.0);
    }
}

/// Fills an output buffer (`ch` channels) from the shared state.
#[allow(dead_code)]
fn fill(state: &Mutex<State>, out: &mut [f32], ch: usize) {
    let mut s = state.lock();
    let vol = s.volume;
    let playing = s.playing;
    let track = s.track.clone();
    let mut pos = s.pos;
    for frame in out.chunks_mut(ch.max(1)) {
        let (mut l, mut r) = (0.0, 0.0);
        if playing {
            if let Some(t) = &track {
                let i = pos as usize * 2;
                if i + 1 < t.data.len() {
                    l = t.data[i] * vol;
                    r = t.data[i + 1] * vol;
                }
                pos += 1.0;
            }
        }
        match frame.len() {
            0 => {}
            1 => frame[0] = (l + r) * 0.5,
            _ => {
                frame[0] = l;
                frame[1] = r;
                for x in frame.iter_mut().skip(2) {
                    *x = 0.0;
                }
            }
        }
    }
    s.pos = pos;
}

#[cfg(windows)]
fn start_output(state: Arc<Mutex<State>>) -> (u32, bool, String) {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("audio".into())
        .spawn(move || {
            let host = cpal::default_host();
            let Some(dev) = host.default_output_device() else {
                let _ = tx.send((48000, false, String::new()));
                return;
            };
            let name = dev.description().map(|d| d.to_string()).unwrap_or_default();
            let Ok(cfg) = dev.default_output_config() else {
                let _ = tx.send((48000, false, name));
                return;
            };
            let rate = cfg.sample_rate();
            let ch = cfg.channels() as usize;
            let fmt = cfg.sample_format();
            let conf: cpal::StreamConfig = cfg.into();
            let err = |e: cpal::Error| log::warn!("audio : {e}");
            let st = state.clone();
            let stream = match fmt {
                cpal::SampleFormat::F32 => dev.build_output_stream(
                    conf,
                    move |d: &mut [f32], _: &cpal::OutputCallbackInfo| fill(&st, d, ch),
                    err,
                    None,
                ),
                cpal::SampleFormat::I16 => {
                    let mut buf = vec![];
                    dev.build_output_stream(
                        conf,
                        move |d: &mut [i16], _: &cpal::OutputCallbackInfo| {
                            buf.resize(d.len(), 0.0);
                            fill(&st, &mut buf, ch);
                            for (o, v) in d.iter_mut().zip(buf.iter()) {
                                *o = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                            }
                        },
                        err,
                        None,
                    )
                }
                cpal::SampleFormat::I32 => {
                    let mut buf = vec![];
                    dev.build_output_stream(
                        conf,
                        move |d: &mut [i32], _: &cpal::OutputCallbackInfo| {
                            buf.resize(d.len(), 0.0);
                            fill(&st, &mut buf, ch);
                            for (o, v) in d.iter_mut().zip(buf.iter()) {
                                *o = (v.clamp(-1.0, 1.0) as f64 * i32::MAX as f64) as i32;
                            }
                        },
                        err,
                        None,
                    )
                }
                other => {
                    log::warn!("audio : format de sortie non géré {other:?}");
                    let _ = tx.send((rate, false, name));
                    return;
                }
            };
            let Ok(stream) = stream else {
                let _ = tx.send((rate, false, name));
                return;
            };
            let ok = stream.play().is_ok();
            let _ = tx.send((rate, ok, name));
            // the stream lives as long as the program runs
            loop {
                std::thread::park();
            }
        })
        .ok();
    rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or((48000, false, String::new()))
}

#[cfg(not(windows))]
fn start_output(_state: Arc<Mutex<State>>) -> (u32, bool, String) {
    // no sound output outside Windows (test build): the track is decoded, nothing is played
    (48000, false, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reader returning its bytes in small, odd-sized pieces (samples split across reads).
    struct Chunked(Vec<u8>, usize);
    impl Read for Chunked {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let n = out.len().min(7).min(self.0.len() - self.1);
            out[..n].copy_from_slice(&self.0[self.1..self.1 + n]);
            self.1 += n;
            Ok(n)
        }
    }

    #[test]
    fn samples_split_across_reads() {
        let want: Vec<f32> = (0..1001).map(|i| i as f32 * 0.25 - 3.0).collect();
        let bytes: Vec<u8> = want.iter().flat_map(|v| v.to_le_bytes()).collect();
        for expected in [0, 10, 1002, 5000] {
            let got = read_samples(Chunked(bytes.clone(), 0), expected, &AtomicBool::new(false)).unwrap();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn cancel_stops_reading() {
        let r = std::io::repeat(0);
        let cancel = AtomicBool::new(true);
        assert!(read_samples(r, 16, &cancel).is_err());
    }

    #[test]
    fn expected_samples_bounded() {
        assert_eq!(expected_samples(0.0, 48000), 0);
        assert_eq!(expected_samples(f64::NAN, 48000), 0);
        assert_eq!(expected_samples(10.0, 48000), 11 * 48000 * 2);
        assert_eq!(expected_samples(1e9, 48000), expected_samples(4.0 * 3600.0, 48000));
    }

    /// Real ffmpeg (CM_TEST_AUDIO=movie with sound): full decode, then a decode cancelled after 50 ms.
    #[test]
    #[ignore]
    fn decode_and_cancel_real_file() {
        let Ok(p) = std::env::var("CM_TEST_AUDIO") else { return };
        let path = Path::new(&p);
        let t0 = std::time::Instant::now();
        let t = decode(path, 48000, 0.0, &AtomicBool::new(false)).unwrap();
        eprintln!("full: {} samples in {:.2} s", t.data.len(), t0.elapsed().as_secs_f64());
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            c2.store(true, Ordering::Relaxed);
        });
        let t0 = std::time::Instant::now();
        assert!(decode(path, 48000, 0.0, &cancel).is_err());
        eprintln!("cancelled after {:.3} s", t0.elapsed().as_secs_f64());
        assert!(t0.elapsed().as_secs_f64() < 1.0);
    }
}
