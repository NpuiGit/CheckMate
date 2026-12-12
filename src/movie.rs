//! QuickTime / MP4: ffprobe (info) and ffmpeg (decoding to 8-bit RGBA sent through a pipe).
//! ffmpeg.exe and ffprobe.exe ship in the `ffmpeg` folder next to CheckMate.exe.

use crate::color::Meta;
use crate::readers::{Pixels, Yuv};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

/// Forced ffmpeg folder (dev build launched from CheckMate: it has no ffmpeg next to its exe).
pub const FFMPEG_DIR_VAR: &str = "CHECKMATE_FFMPEG_DIR";

pub fn tool_path(name: &str) -> PathBuf {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    if let Some(dir) = std::env::var_os(FFMPEG_DIR_VAR) {
        let cand = PathBuf::from(dir).join(&exe);
        if cand.exists() {
            return cand;
        }
    }
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            for cand in [dir.join("ffmpeg").join(&exe), dir.join(&exe), dir.join("ffmpeg").join("bin").join(&exe)] {
                if cand.exists() {
                    return cand;
                }
            }
        }
    }
    PathBuf::from(exe)
}

/// Is the tool available (next to the exe or in the PATH)?
pub fn tool(name: &str) -> Option<PathBuf> {
    let p = tool_path(name);
    let ok = command(name)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        Some(p)
    } else {
        None
    }
}

pub fn command_pub(name: &str) -> Command {
    command(name)
}

/// ffmpeg working in the background (cache filling, sound track, scene detection): below normal priority, so that
/// a fast decode using every core leaves the interface and the display smooth. With idle cores, it runs as fast.
pub fn background(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = command(name);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
        c.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    c
}

fn command(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(tool_path(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no flashing console
    }
    c
}

#[derive(Clone, Debug, Default)]
pub struct MovieInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub count: usize,
    pub codec: String,
    pub color_space: String,
    pub color_range: String,
    pub pix_fmt: String,
    pub profile: String,
    pub bit_rate: u64,
    pub duration: f64,
    pub file_size: u64,
    pub audio: Option<crate::audio::AudioInfo>,
    pub meta: Meta,
}

fn parse_rate(s: &str) -> f64 {
    let mut it = s.split('/');
    let a: f64 = it.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0.0);
    let b: f64 = it.next().and_then(|x| x.trim().parse().ok()).unwrap_or(1.0);
    if b > 0.0 {
        a / b
    } else {
        0.0
    }
}

/// "01:00:10:05" or "01:00:10;05" (drop frame) -> [h, m, s, f]
pub fn parse_tc(s: &str) -> Option<[u32; 4]> {
    let v: Vec<u32> = s.split([':', ';', '.']).filter_map(|x| x.trim().parse().ok()).collect();
    (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
}

/// Full metadata of a movie (ffprobe: container, tracks and their tags), as text.
pub fn metadata(path: &Path) -> Vec<(String, String)> {
    let Ok(out) = command("ffprobe")
        .args(["-v", "error", "-show_format", "-show_streams", "-of", "json"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
    else {
        return vec![];
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else { return vec![] };
    let mut res = vec![];
    fn flat(prefix: &str, v: &serde_json::Value, res: &mut Vec<(String, String)>) {
        if let Some(o) = v.as_object() {
            for (k, x) in o {
                let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                match x {
                    serde_json::Value::Object(_) => flat(&key, x, res),
                    serde_json::Value::String(s) => res.push((key, s.clone())),
                    other => res.push((key, other.to_string())),
                }
            }
        }
    }
    flat("format", &v["format"], &mut res);
    if let Some(st) = v["streams"].as_array() {
        for (i, s) in st.iter().enumerate() {
            let kind = s["codec_type"].as_str().unwrap_or("?");
            flat(&format!("stream{i} ({kind})"), s, &mut res);
        }
    }
    res
}

pub fn probe(path: &Path) -> Result<MovieInfo, String> {
    let out = command("ffprobe")
        // a single call for image and sound (each ffprobe launch costs a network round trip)
        .args(["-v", "error", "-show_entries",
               "stream=codec_type,width,height,sample_aspect_ratio,avg_frame_rate,r_frame_rate,nb_frames,duration,codec_name,color_trc,color_primaries,color_space,color_range,pix_fmt,profile,bit_rate,sample_rate,channels,channel_layout,sample_fmt:stream_tags=timecode:format=duration,bit_rate,size:format_tags=timecode",
               "-of", "json"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| crate::tf!("ffprobe introuvable ({e}) : le dossier ffmpeg doit être à côté de CheckMate.exe", "ffprobe not found ({e}): the ffmpeg folder must be next to CheckMate.exe"))?;
    if !out.status.success() {
        return Err(crate::tf!(
            "QuickTime illisible : {}",
            "Unreadable QuickTime: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let s = streams
        .iter()
        .find(|s| s["codec_type"].as_str() == Some("video"))
        .ok_or(crate::i18n::tr("aucune piste vidéo"))?;
    let gs = |k: &str| s[k].as_str().unwrap_or("").to_string();
    let mut info = MovieInfo {
        width: s["width"].as_u64().unwrap_or(0) as u32,
        height: s["height"].as_u64().unwrap_or(0) as u32,
        codec: gs("codec_name"),
        color_space: gs("color_space"),
        color_range: gs("color_range"),
        pix_fmt: gs("pix_fmt"),
        profile: gs("profile"),
        ..Default::default()
    };
    info.fps = parse_rate(&gs("avg_frame_rate"));
    if info.fps.is_nan() || info.fps <= 0.0 {
        info.fps = parse_rate(&gs("r_frame_rate"));
    }
    if info.fps.is_nan() || info.fps <= 0.0 {
        info.fps = 25.0;
    }
    let dur: f64 = gs("duration")
        .parse()
        .ok()
        .or_else(|| v["format"]["duration"].as_str().and_then(|d| d.parse().ok()))
        .unwrap_or(0.0);
    info.count = gs("nb_frames").parse().unwrap_or(0);
    if info.count == 0 {
        info.count = (dur * info.fps).round() as usize;
    }
    info.duration = dur;
    info.bit_rate = gs("bit_rate")
        .parse()
        .ok()
        .or_else(|| v["format"]["bit_rate"].as_str().and_then(|b| b.parse().ok()))
        .unwrap_or(0);
    info.file_size = v["format"]["size"].as_str().and_then(|b| b.parse().ok()).unwrap_or(0);
    info.audio = streams.iter().find(|s| s["codec_type"].as_str() == Some("audio")).and_then(crate::audio::from_stream);
    info.meta.color_trc = gs("color_trc");
    info.meta.color_primaries = gs("color_primaries");
    // non-square pixels (anamorphic): sample_aspect_ratio "2:1"
    let sar = gs("sample_aspect_ratio");
    if let Some((a, b)) = sar.split_once(':') {
        if let (Ok(a), Ok(b)) = (a.trim().parse::<f32>(), b.trim().parse::<f32>()) {
            if a > 0.0 && b > 0.0 {
                info.meta.pixel_aspect = Some(a / b);
            }
        }
    }
    let tc = s["tags"]["timecode"].as_str().or_else(|| v["format"]["tags"]["timecode"].as_str()).unwrap_or("");
    info.meta.timecode = parse_tc(tc);
    info.meta.tc_at = 1;
    for k in ["color_primaries", "color_trc", "color_space", "color_range", "codec_name"] {
        let val = gs(k);
        if !val.is_empty() {
            info.meta.text.push((k.to_string(), val));
        }
    }
    Ok(info)
}

/// In-memory storage format: 8-bit YUV with the file's subsampling when
/// possible (much more compact), otherwise RGBA (videos with alpha, RGB…).
fn yuv_target(pix_fmt: &str) -> Option<&'static str> {
    let p = pix_fmt;
    if p.starts_with("yuva") || p.is_empty() {
        return None;
    }
    let j = p.starts_with("yuvj");
    if !(p.starts_with("yuv") || j) {
        return None;
    }
    Some(match (p.contains("420"), p.contains("422"), p.contains("444"), j) {
        (true, _, _, false) => "yuv420p",
        (true, _, _, true) => "yuvj420p",
        (_, true, _, false) => "yuv422p",
        (_, true, _, true) => "yuvj422p",
        (_, _, true, false) => "yuv444p",
        (_, _, true, true) => "yuvj444p",
        _ => return None,
    })
}

/// Decodes the whole movie, calls `on_frame(index, pixels)`; stops if `on_frame` returns false.
pub fn decode(path: &Path, info: &MovieInfo, on_frame: impl FnMut(usize, Pixels) -> bool) -> Result<usize, String> {
    decode_from(path, info, 0, on_frame)
}

/// Like `decode`, starting at image `start` (0-based): ffmpeg seeks just before
/// (accurate seek); `on_frame` gets absolute indices. Returns the index after the last image read.
pub fn decode_from(
    path: &Path,
    info: &MovieInfo,
    start: usize,
    mut on_frame: impl FnMut(usize, Pixels) -> bool,
) -> Result<usize, String> {
    let (w, h) = (info.width as usize, info.height as usize);
    if w == 0 || h == 0 {
        return Err(crate::i18n::tr("taille vidéo inconnue").into());
    }
    // damaged or malicious file: an absurd size would crash the allocation
    crate::readers::check_size(info.width as i64, info.height as i64)?;
    // YUV -> RGB matrix: the file's, otherwise Rec.709 for HD (ffmpeg uses Rec.601 by default)
    let (matrix, kr, kb) = match info.color_space.as_str() {
        "bt709" => ("bt709", 0.2126, 0.0722),
        "bt470bg" | "smpte170m" => ("bt601", 0.299, 0.114),
        "bt2020nc" | "bt2020c" => ("bt2020", 0.2627, 0.0593),
        "fcc" => ("fcc", 0.30, 0.11),
        "smpte240m" => ("smpte240m", 0.212, 0.087),
        _ => {
            if h >= 720 {
                ("bt709", 0.2126, 0.0722)
            } else {
                ("bt601", 0.299, 0.114)
            }
        }
    };
    let yuv = yuv_target(&info.pix_fmt);
    let mut cmd = background("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]);
    if start > 0 {
        // half an image before the wanted one: the first image output is indeed `start`
        let fps = if info.fps > 0.0 { info.fps } else { 25.0 };
        cmd.args(["-ss", &format!("{:.6}", (start as f64 - 0.5) / fps)]);
    }
    cmd.arg("-i").arg(path).args(["-map", "0:v:0"]);
    let (size, cw, ch) = match yuv {
        Some(fmt) => {
            let (cw, ch) = Yuv::plane_sizes(w as u32, h as u32, fmt);
            cmd.args(["-f", "rawvideo", "-pix_fmt", fmt, "-"]);
            (w * h + 2 * (cw * ch) as usize, cw, ch)
        }
        None => {
            let vf =
                format!("scale=in_color_matrix={matrix}:out_range=full:flags=bicubic+accurate_rnd+full_chroma_int");
            cmd.args(["-vf", &vf, "-f", "rawvideo", "-pix_fmt", "rgba", "-"]);
            (w * h * 4, 0, 0)
        }
    };
    let full = info.pix_fmt.starts_with("yuvj") || info.color_range == "pc";
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| {
        crate::tf!(
            "ffmpeg introuvable ({e}) : le dossier ffmpeg doit être à côté de CheckMate.exe",
            "ffmpeg not found ({e}): the ffmpeg folder must be next to CheckMate.exe"
        )
    })?;
    let mut out = child.stdout.take().unwrap();
    let mut i = start;
    loop {
        // YUV: padded to 4 bytes (GPU upload), the three planes stay in this single buffer
        let mut buf = vec![0u8; if yuv.is_some() { size.next_multiple_of(4) } else { size }];
        let mut got = 0;
        while got < size {
            match out.read(&mut buf[got..size]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e.to_string());
                }
            }
        }
        if got < size {
            break;
        }
        let px = if yuv.is_some() {
            Pixels::Yuv(Arc::new(Yuv::from_planes(buf, w as u32, h as u32, cw, ch, kr, kb, full)))
        } else {
            Pixels::U8(buf)
        };
        if !on_frame(i, px) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(i);
        }
        i += 1;
    }
    let _ = child.wait();
    Ok(i)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Compares the in-house YUV conversion with ffmpeg's RGBA conversion (CM_TEST_MOV=file).
    #[test]
    #[ignore]
    fn yuv_matches_ffmpeg() {
        let Ok(p) = std::env::var("CM_TEST_MOV") else { return };
        let path = Path::new(&p);
        let info = probe(path).unwrap();
        let mut a = None;
        decode(path, &info, |i, px| {
            if i == 5 {
                a = Some(px);
                return false;
            }
            true
        })
        .unwrap();
        let mut info2 = info.clone();
        info2.pix_fmt = "rgba".into();
        let mut b = None;
        decode(path, &info2, |i, px| {
            if i == 5 {
                b = Some(px);
                return false;
            }
            true
        })
        .unwrap();
        let (Some(Pixels::Yuv(y)), Some(Pixels::U8(rgba))) = (a, b) else { panic!("formats") };
        let _ = y.to_rgba(info.width, info.height);
        let t = std::time::Instant::now();
        let ours = y.to_rgba(info.width, info.height);
        eprintln!("conversion : {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        let (mut sum, mut mx, mut big) = (0f64, 0i32, 0usize);
        for (p, q) in ours.iter().zip(rgba.iter()) {
            let d = (*p as i32 - *q as i32).abs();
            sum += d as f64;
            mx = mx.max(d);
            if d > 16 {
                big += 1;
            }
        }
        eprintln!("> 16 : {:.4} %", big as f64 * 100.0 / ours.len() as f64);
        let mean = sum / ours.len() as f64;
        eprintln!("{} : écart moyen {:.3}, max {} ; mémoire {} vs {} octets", p, mean, mx, y.bytes(), rgba.len());
        assert!(mean < 1.5);
    }
}
