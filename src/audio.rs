//! Media sound: track decoded by ffmpeg (stereo, float, at the sound card's sample rate),
//! played by cpal (WASAPI on Windows) and synced to the image.

use crate::movie;
use parking_lot::Mutex;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Duration;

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
    let mut child = movie::background("ffmpeg")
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
        return Err("no sound".into());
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
            return Err("cancelled".into());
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

/// Sound output: a thread keeps the cpal stream on the default device of the system, and opens it again when that
/// device changes; the interface drives the shared state.
pub struct Audio {
    state: Arc<Mutex<State>>,
    /// sample rate the tracks are decoded at: the one of the first device, kept with the next ones
    pub rate: u32,
    /// a device is playing
    ok: Arc<AtomicBool>,
}

impl Audio {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(State { track: None, pos: 0.0, playing: false, volume: 1.0 }));
        let ok = Arc::new(AtomicBool::new(false));
        let rate = start_output(state.clone(), ok.clone());
        Audio { state, rate, ok }
    }

    /// Sound can be heard: there is an output device.
    pub fn ok(&self) -> bool {
        self.ok.load(Ordering::Relaxed)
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

/// Keeps an output open for as long as the program runs. `open` starts one on the current device and is given a sender
/// to tell that it stopped working (device unplugged, another one chosen in Windows); the next one is opened after
/// `pause`. `tried` is called after each attempt.
#[cfg_attr(not(windows), allow(dead_code))]
fn keep_output<S>(
    ok: &AtomicBool,
    pause: Duration,
    mut open: impl FnMut(Sender<()>) -> Option<S>,
    mut tried: impl FnMut(),
) -> ! {
    loop {
        let (lost_tx, lost) = channel();
        let stream = open(lost_tx);
        ok.store(stream.is_some(), Ordering::Relaxed);
        tried();
        if stream.is_some() {
            // a sender dropped without a word: the stream is dead too
            let _ = lost.recv();
        }
        ok.store(false, Ordering::Relaxed);
        drop(stream);
        std::thread::sleep(pause);
    }
}

/// Starts the thread of the sound output; returns the sample rate for the tracks.
#[cfg(windows)]
fn start_output(state: Arc<Mutex<State>>, ok: Arc<AtomicBool>) -> u32 {
    use std::sync::OnceLock;
    /// Pause before opening a device again: the notifications of a change come in a burst.
    const PAUSE: Duration = Duration::from_secs(1);
    let rate = Arc::new(OnceLock::new());
    let (tx, rx) = channel();
    let first = rate.clone();
    std::thread::Builder::new()
        .name("audio".into())
        .spawn(move || {
            // a device that fails over and over is logged once
            let mut last = String::new();
            keep_output(
                &ok,
                PAUSE,
                |lost| {
                    let res = open_output(&state, &first, lost);
                    let line = match &res {
                        Ok((_, name)) => format!("sound: {name}"),
                        Err(e) => format!("sound: no output ({e})"),
                    };
                    if line != last {
                        log::info!("{line}");
                        last = line;
                    }
                    res.ok().map(|(stream, _)| stream)
                },
                || {
                    let _ = tx.send(());
                },
            )
        })
        .ok();
    let _ = rx.recv_timeout(Duration::from_secs(3));
    *rate.get_or_init(|| 48000)
}

/// Opens a stream on the default device, with the device's name. `rate` is set by the first device; Windows converts
/// from it for the next ones (cpal asks for it on every output stream).
#[cfg(windows)]
fn open_output(
    state: &Arc<Mutex<State>>,
    rate: &std::sync::OnceLock<u32>,
    lost: Sender<()>,
) -> Result<(cpal::Stream, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{ErrorKind, SampleFormat};
    let dev = cpal::default_host().default_output_device().ok_or("no device")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let fmt = cfg.sample_format();
    let mut conf: cpal::StreamConfig = cfg.into();
    conf.sample_rate = *rate.get_or_init(|| conf.sample_rate);
    let err = move |e: cpal::Error| {
        // the stream goes on after these
        if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged) {
            let _ = lost.send(());
        }
    };
    let st = state.clone();
    let stream = match fmt {
        SampleFormat::F32 => build(&dev, conf, st, |v| v, err),
        SampleFormat::I16 => build(&dev, conf, st, |v| (v.clamp(-1.0, 1.0) * 32767.0) as i16, err),
        SampleFormat::I32 => build(&dev, conf, st, |v| (v.clamp(-1.0, 1.0) as f64 * i32::MAX as f64) as i32, err),
        other => return Err(format!("sample format {other:?} not supported")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, dev.description().map(|d| d.to_string()).unwrap_or_default()))
}

/// Stream of samples converted by `conv` from the shared state.
#[cfg(windows)]
fn build<T: cpal::SizedSample + 'static>(
    dev: &cpal::Device,
    conf: cpal::StreamConfig,
    state: Arc<Mutex<State>>,
    conv: fn(f32) -> T,
    err: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, cpal::Error> {
    use cpal::traits::DeviceTrait;
    let ch = conf.channels as usize;
    let mut buf = vec![];
    dev.build_output_stream(
        conf,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            buf.resize(out.len(), 0.0);
            fill(&state, &mut buf, ch);
            for (o, v) in out.iter_mut().zip(&buf) {
                *o = conv(*v);
            }
        },
        err,
        None,
    )
}

#[cfg(not(windows))]
fn start_output(_state: Arc<Mutex<State>>, _ok: Arc<AtomicBool>) -> u32 {
    // no sound output outside Windows (test build): the track is decoded, nothing is played
    48000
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

    /// Device missing, then plugged in, then replaced: an output is opened each time, and `ok` follows.
    #[test]
    fn output_is_opened_again() {
        let ok = Arc::new(AtomicBool::new(false));
        let (seen_tx, seen) = channel();
        let (o, mut n) = (ok.clone(), 0);
        std::thread::spawn(move || {
            let open = |lost: Sender<()>| {
                n += 1;
                let _ = seen_tx.send((n, lost.clone()));
                (n > 1).then_some(lost)
            };
            keep_output(&o, Duration::from_millis(5), open, || ())
        });
        let next = || seen.recv_timeout(Duration::from_secs(10)).unwrap();
        let on =
            || (0..2000).any(|_| ok.load(Ordering::Relaxed) || (std::thread::sleep(Duration::from_millis(1)), false).1);
        assert_eq!(next().0, 1);
        let (n, lost) = next();
        assert!(n == 2 && on());
        lost.send(()).unwrap();
        assert_eq!(next().0, 3);
        assert!(on());
        assert!(seen.recv_timeout(Duration::from_millis(50)).is_err(), "kept while it works");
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
