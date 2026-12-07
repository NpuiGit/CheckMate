//! Son des médias : piste décodée par ffmpeg (stéréo, flottant, à la fréquence de la carte son),
//! jouée par cpal (WASAPI sous Windows) et calée sur l'image.

use crate::movie;
use parking_lot::Mutex;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;

/// Infos de la piste son d'un fichier (ffprobe).
#[derive(Clone, Debug, Default)]
pub struct AudioInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub layout: String,
    pub bit_rate: u64,
    pub duration: f64,
    pub sample_fmt: String,
}

/// Piste décodée : stéréo entrelacée, flottant, à `rate` Hz.
pub struct Track {
    pub rate: u32,
    pub data: Vec<f32>,
}

impl Track {
    pub fn bytes(&self) -> usize {
        self.data.len() * 4
    }
}

/// Première piste son du fichier, s'il y en a une.
pub fn probe(path: &Path) -> Option<AudioInfo> {
    let out = movie::command_pub("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name,sample_rate,channels,channel_layout,bit_rate,duration,sample_fmt",
            "-of",
            "json",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    from_stream(v["streams"].get(0)?)
}

/// Infos son d'une piste décrite par ffprobe (JSON).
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

/// Décode toute la piste son en stéréo flottant à `rate` Hz.
pub fn decode(path: &Path, rate: u32) -> Result<Track, String> {
    let mut child = movie::command_pub("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-vn", "-map", "0:a:0", "-ac", "2", "-ar", &rate.to_string(), "-f", "f32le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut bytes = vec![];
    child.stdout.take().unwrap().read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let _ = child.wait();
    let data: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    if data.is_empty() {
        return Err("aucun son".into());
    }
    Ok(Track { rate, data })
}

struct State {
    track: Option<Arc<Track>>,
    /// position de lecture, en échantillons stéréo
    pos: f64,
    playing: bool,
    volume: f32,
}

/// Sortie son : un fil garde le flux cpal ; l'interface pilote l'état partagé.
pub struct Audio {
    state: Arc<Mutex<State>>,
    /// fréquence de la carte son (les pistes sont décodées à cette fréquence)
    pub rate: u32,
    /// carte son disponible
    pub ok: bool,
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

    /// Joue depuis `secs` ; ne recale la position que si l'écart avec le son dépasse `tol` secondes.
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

/// Remplit un tampon de sortie (`ch` canaux) depuis l'état partagé.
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
            // le flux vit tant que le programme tourne
            loop {
                std::thread::park();
            }
        })
        .ok();
    rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or((48000, false, String::new()))
}

#[cfg(not(windows))]
fn start_output(_state: Arc<Mutex<State>>) -> (u32, bool, String) {
    // pas de sortie son hors Windows (version de test) : la piste est décodée, rien n'est joué
    (48000, false, String::new())
}
