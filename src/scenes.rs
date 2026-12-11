//! Scene detection: finds the cuts of an edit (a movie) with ffmpeg's scene score, in the background.
//!
//! A separate ffmpeg process reads the movie scaled down and prints one score per image (0 = same image,
//! 1 = completely different). It runs at a lower priority with half the cores for decoding, so it never
//! competes with the cache readers. The cuts are then picked from the scores by `detect`.

use crate::movie::MovieInfo;
use parking_lot::Mutex;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// Width of the images analysed: the score doesn't need more, and scaling down early keeps ffmpeg light.
const WIDTH: u32 = 192;

/// An analysis running in the background.
pub struct Job {
    /// images in the movie (for the progress)
    pub count: usize,
    done: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Result<Vec<i64>, String>>>>,
}

impl Job {
    /// Starts the analysis of `path`; `wake` is called when it ends.
    pub fn start(path: &Path, info: &MovieInfo, wake: impl Fn() + Send + 'static) -> Job {
        let job = Job {
            count: info.count,
            done: Arc::new(AtomicUsize::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            result: Arc::new(Mutex::new(None)),
        };
        let (p, done, cancel, result) = (path.to_path_buf(), job.done.clone(), job.cancel.clone(), job.result.clone());
        std::thread::Builder::new()
            .name("scene-detect".into())
            .spawn(move || {
                let r = scores(&p, &done, &cancel).map(|s| detect(&s));
                *result.lock() = Some(r);
                wake();
            })
            .ok();
        job
    }
    /// Share of the movie analysed, 0 to 1.
    pub fn progress(&self) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        (self.done.load(Ordering::Relaxed) as f32 / self.count as f32).clamp(0.0, 1.0)
    }
    /// The result once the analysis is over: first frame of each new shot (movie frames start at 1).
    pub fn take(&self) -> Option<Result<Vec<i64>, String>> {
        self.result.lock().take()
    }
}

impl Drop for Job {
    /// A job dropped (cancelled, other movie) stops its ffmpeg.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Scene score of every image of the movie (index 0 = first image), read from ffmpeg.
fn scores(path: &Path, done: &AtomicUsize, cancel: &AtomicBool) -> Result<Vec<f32>, String> {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let threads = (cores / 2).max(1).to_string();
    // select is always true, but it computes `scene` for every image; metadata prints it
    let vf = format!(
        "scale={WIDTH}:-2:flags=fast_bilinear,select='gte(scene\\,0)',metadata=print:key=lavfi.scene_score:file=-"
    );
    let mut cmd = crate::movie::command_pub("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS: the cache readers keep the priority
        cmd.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    cmd.args(["-v", "error", "-nostdin", "-threads", &threads])
        .arg("-i")
        .arg(path)
        .args(["-map", "0:v:0", "-an", "-sn", "-vf", &vf, "-f", "null", "-"]);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| {
        crate::tf!(
            "ffmpeg introuvable ({e}) : le dossier ffmpeg doit être à côté de CheckMate.exe",
            "ffmpeg not found ({e}): the ffmpeg folder must be next to CheckMate.exe"
        )
    })?;
    // stderr read aside: a full pipe would block ffmpeg
    let mut err = child.stderr.take().unwrap();
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let mut out: Vec<f32> = vec![];
    let mut index: Option<usize> = None;
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(String::new());
        }
        let Ok(line) = line else { break };
        if let Some((i, score)) = parse_line(&line, &mut index) {
            if out.len() <= i {
                out.resize(i + 1, 0.0);
            }
            out[i] = score;
            done.store(i + 1, Ordering::Relaxed);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let err = err_reader.join().unwrap_or_default();
    if !status.success() && out.is_empty() {
        return Err(crate::tf!(
            "Détection des plans impossible : {}",
            "Scene detection failed: {}",
            err.lines().last().unwrap_or("ffmpeg").trim()
        ));
    }
    Ok(out)
}

/// One line printed by ffmpeg's metadata filter: "frame:12 pts:… pts_time:…" gives the image,
/// the next "lavfi.scene_score=0.42" its score.
fn parse_line(line: &str, index: &mut Option<usize>) -> Option<(usize, f32)> {
    if let Some(rest) = line.strip_prefix("frame:") {
        *index = rest.split_whitespace().next().and_then(|n| n.parse().ok());
        return None;
    }
    let v = line.strip_prefix("lavfi.scene_score=")?.trim().parse::<f32>().ok()?;
    Some((index.take()?, if v.is_finite() { v } else { 0.0 }))
}

/// Images on each side used for the local level of change (motion, grain, flicker).
const AROUND: usize = 6;

/// Cuts from the scene scores: first frame of each new shot, numbered from 1 like the movie's frames.
///
/// A cut is a score clearly above its neighbours (a peak, not continuous motion): either high and well above
/// the local level, or lower (dark shots, similar shots) but far above a calm neighbourhood.
pub fn detect(scores: &[f32]) -> Vec<i64> {
    let n = scores.len();
    let mut cuts: Vec<i64> = vec![];
    for i in 1..n {
        let s = scores[i];
        if s < 0.1 {
            continue;
        }
        // a peak: highest within 2 images on each side (a flash or a dissolve gives one cut, not several)
        let (a, b) = (i.saturating_sub(2).max(1), (i + 2).min(n - 1));
        if (a..=b).any(|j| j != i && (scores[j] > s || (scores[j] == s && j < i))) {
            continue;
        }
        let (a, b) = (i.saturating_sub(AROUND).max(1), (i + AROUND).min(n - 1));
        let others: Vec<f32> = (a..=b).filter(|&j| j + 1 < i || j > i + 1).map(|j| scores[j]).collect();
        let local = if others.is_empty() { 0.0 } else { others.iter().sum::<f32>() / others.len() as f32 };
        if (s >= 0.3 && s >= 2.0 * local) || s >= 3.0 * local + 0.08 {
            cuts.push(i as i64 + 1);
        }
    }
    cuts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calm(n: usize) -> Vec<f32> {
        (0..n).map(|i| 0.01 + (i % 3) as f32 * 0.005).collect()
    }

    #[test]
    fn hard_cuts_are_found() {
        let mut s = calm(100);
        s[30] = 0.6;
        s[70] = 0.45;
        assert_eq!(detect(&s), vec![31, 71]);
    }

    /// A cut between two dark or similar shots scores low, but stands out of a calm neighbourhood.
    #[test]
    fn soft_cut_in_calm_shots() {
        let mut s = calm(60);
        s[20] = 0.15;
        assert_eq!(detect(&s), vec![21]);
    }

    /// Fast motion keeps the score high on every image: no cut, unless a real peak stands out.
    #[test]
    fn motion_is_not_a_cut() {
        let mut s: Vec<f32> = (0..80).map(|i| 0.25 + (i % 4) as f32 * 0.05).collect();
        assert!(detect(&s).is_empty());
        s[40] = 0.9;
        assert_eq!(detect(&s), vec![41]);
    }

    /// A flash (into and out of a white image) or two close peaks give one cut.
    #[test]
    fn close_peaks_give_one_cut() {
        let mut s = calm(50);
        s[10] = 0.7;
        s[11] = 0.65;
        assert_eq!(detect(&s), vec![11]);
    }

    /// End to end with ffmpeg (skipped when it isn't installed): three generated shots, two cuts.
    #[test]
    fn finds_cuts_in_a_movie() {
        if crate::movie::tool("ffmpeg").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("cm_scenes_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mov = dir.join("cuts.mov");
        let ok = crate::movie::command_pub("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2", "-f", "lavfi", "-i"])
            .args(["mandelbrot=s=320x180:r=25", "-f", "lavfi", "-i", "smptebars=s=320x180:r=25:d=1"])
            .args(["-filter_complex", "[1]trim=duration=2,setpts=PTS-STARTPTS[m];[0][m][2]concat=n=3:v=1[v]"])
            .args(["-map", "[v]", "-pix_fmt", "yuv420p"])
            .arg(&mov)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            let s = scores(&mov, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
            assert_eq!(s.len(), 125);
            assert_eq!(detect(&s), vec![51, 101]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_ffmpeg_lines() {
        let mut idx = None;
        let mut got = vec![];
        for l in [
            "frame:0    pts:0       pts_time:0",
            "lavfi.scene_score=0.000000",
            "frame:50   pts:25600   pts_time:2",
            "lavfi.scene_score=0.456764",
        ] {
            if let Some(x) = parse_line(l, &mut idx) {
                got.push(x);
            }
        }
        assert_eq!(got, vec![(0, 0.0), (50, 0.456764)]);
    }
}
