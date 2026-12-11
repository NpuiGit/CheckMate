//! Shot matching: finds which project shot each part of an edit comes from, and the frames used (cut in / out).
//!
//! Each image is reduced to a tiny grey thumbnail (`TW` × `TH`), and two thumbnails are compared by the
//! correlation of their **ranks** (Spearman): only the order of the cells' brightness counts, so a linear EXR and
//! the graded, tone-mapped video of the same frame still match, without any color conversion.
//!
//! The candidates are, for each shot, the latest version of the first department found among `DEPTS` (priority
//! order). Their images are read in the background, one in `STEP` first (coarse index, kept on disk so a second
//! analysis reads nothing), then around the best frame to find the exact offset.

use crate::readers::Frame;
use crate::scanner::{self, SeqKind, Sequence, Shot};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// Thumbnail size: 16:9, enough to tell shots apart, tiny to compare.
pub const TW: usize = 64;
pub const TH: usize = 36;
const N: usize = TW * TH;

/// Departments looked into, by priority.
pub const DEPTS: [&str; 3] = ["flame", "compositing", "motion"];
/// Coarse index: one image in STEP.
const STEP: i64 = 6;
/// Lowest correlation accepted for a match, and lead needed over the best other shot.
const MIN_SCORE: f32 = 0.8;
const MIN_LEAD: f32 = 0.04;

/// A part of the edit and the project shot it comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShotMatch {
    /// frames of the edit (movie frames, from 1)
    pub start: i64,
    pub end: i64,
    pub shot: String,
    pub dept: String,
    /// version number (v012 → 12)
    pub version: i64,
    /// frames of the shot used
    pub cut_in: i64,
    pub cut_out: i64,
}

impl ShotMatch {
    /// "0030 · compositing v012 · 1012-1045"
    pub fn label(&self) -> String {
        format!("{} · {} v{:03} · {}-{}", self.shot, self.dept, self.version, self.cut_in, self.cut_out)
    }
}

/// Ranks of a thumbnail's cells, doubled (ties get their average rank, kept whole).
pub fn ranks(luma: &[f32]) -> Vec<u16> {
    let mut idx: Vec<usize> = (0..luma.len()).collect();
    idx.sort_by(|a, b| luma[*a].total_cmp(&luma[*b]));
    let mut r = vec![0u16; luma.len()];
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && luma[idx[j + 1]] == luma[idx[i]] {
            j += 1;
        }
        for k in i..=j {
            r[idx[k]] = (i + j) as u16;
        }
        i = j + 1;
    }
    r
}

/// Ranks centred and scaled: the correlation of two signatures is their dot product / N.
/// Empty for a flat image (black, white): it matches nothing.
pub fn signature(ranks: &[u16]) -> Vec<f32> {
    let n = ranks.len() as f32;
    let mean = ranks.iter().map(|r| *r as f32).sum::<f32>() / n;
    let var = ranks.iter().map(|r| (*r as f32 - mean).powi(2)).sum::<f32>() / n;
    if var < 1.0 {
        return vec![];
    }
    let sd = var.sqrt();
    ranks.iter().map(|r| (*r as f32 - mean) / sd).collect()
}

/// Rank correlation of two signatures, -1 to 1 (0 if one is empty).
pub fn corr(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>() / a.len() as f32
}

/// Grey thumbnail of a decoded image: mean luma of each cell (box filter, like ffmpeg's `area` scaling;
/// about 8 × 8 samples per cell at most, so a 4K frame costs little more than an HD one).
pub fn frame_luma(f: &Frame) -> Vec<f32> {
    let (w, h) = (f.w as usize, f.h as usize);
    let (sx, sy) = ((w / (TW * 8)).max(1), (h / (TH * 8)).max(1));
    let mut sum = vec![0.0f32; N];
    let mut cnt = vec![0u32; N];
    for y in (0..h).step_by(sy) {
        let cy = (y * TH / h).min(TH - 1);
        for x in (0..w).step_by(sx) {
            let cx = (x * TW / w).min(TW - 1);
            let p = f.pixel(x as u32, y as u32);
            let l = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
            sum[cy * TW + cx] += if l.is_finite() { l } else { 0.0 };
            cnt[cy * TW + cx] += 1;
        }
    }
    sum.iter().zip(&cnt).map(|(s, c)| s / (*c).max(1) as f32).collect()
}

/// A shot's candidate media: the latest version of its first department in `DEPTS`.
struct Candidate {
    shot: String,
    dept: String,
    version: i64,
    seq: Arc<Sequence>,
    /// signatures read so far, by frame
    sigs: Mutex<HashMap<i64, Vec<f32>>>,
}

impl Candidate {
    fn frames(&self) -> Vec<i64> {
        match self.seq.kind {
            SeqKind::Images => self.seq.frames.keys().copied().collect(),
            SeqKind::Movie => (1..=self.sigs.lock().keys().max().copied().unwrap_or(0)).collect(),
        }
    }
    /// Signature of a frame, read (and kept) if needed; None if the frame doesn't exist or can't be read.
    fn sig(&self, f: i64, cache: &SigCache) -> Option<Vec<f32>> {
        if let Some(s) = self.sigs.lock().get(&f) {
            return Some(s.clone());
        }
        if self.seq.kind != SeqKind::Images {
            return None;
        }
        let path = self.seq.frames.get(&f)?;
        let r = cache.ranks(path)?;
        let s = signature(&r);
        self.sigs.lock().insert(f, s.clone());
        Some(s)
    }
}

/// Ranks of the project images already read, kept on disk: path → (size, mtime, ranks).
#[derive(Default, Serialize, Deserialize)]
struct SigFile {
    #[serde(default)]
    images: HashMap<String, (u64, f64, Vec<u16>)>,
}

struct SigCache {
    file: PathBuf,
    data: Mutex<SigFile>,
    dirty: AtomicBool,
}

impl SigCache {
    fn load() -> Self {
        let file = crate::annotations::data_dir().join("shot_index.json");
        let data = std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        SigCache { file, data: Mutex::new(data), dirty: AtomicBool::new(false) }
    }
    fn stamp(path: &Path) -> Option<(u64, f64)> {
        let m = std::fs::metadata(path).ok()?;
        let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
        Some((m.len(), t))
    }
    /// Ranks of an image: from the index if the file hasn't changed, otherwise decoded.
    fn ranks(&self, path: &Path) -> Option<Vec<u16>> {
        let key = path.to_string_lossy().to_string();
        let stamp = Self::stamp(path)?;
        if let Some((sz, mt, r)) = self.data.lock().images.get(&key) {
            if (*sz, *mt) == stamp && r.len() == N {
                return Some(r.clone());
            }
        }
        let f = crate::readers::read_image(path, None, false).ok()?;
        let r = ranks(&frame_luma(&f));
        self.data.lock().images.insert(key, (stamp.0, stamp.1, r.clone()));
        self.dirty.store(true, Ordering::Relaxed);
        Some(r)
    }
    fn save(&self) {
        if !self.dirty.load(Ordering::Relaxed) {
            return;
        }
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.file.with_extension("json.tmp");
        if let Ok(s) = serde_json::to_string(&*self.data.lock()) {
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }
}

/// Grey thumbnails of every image of a movie (`TW` × `TH` bytes each), from ffmpeg at a low priority.
fn movie_thumbs(path: &Path, cancel: &AtomicBool) -> Vec<Vec<u8>> {
    use std::io::Read;
    use std::process::Stdio;
    let mut cmd = crate::movie::command_pub("ffmpeg");
    crate::scenes::low_priority(&mut cmd);
    let vf = format!("scale={TW}:{TH}:flags=area,format=gray");
    cmd.args(["-v", "error", "-nostdin", "-threads", "2", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-an", "-sn", "-vf", &vf, "-f", "rawvideo", "-"]);
    let Ok(mut child) = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return vec![];
    };
    let mut out = child.stdout.take().unwrap();
    let mut thumbs = vec![];
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            break;
        }
        let mut buf = vec![0u8; N];
        if out.read_exact(&mut buf).is_err() {
            break;
        }
        thumbs.push(buf);
    }
    let _ = child.wait();
    thumbs
}

fn bytes_sig(b: &[u8]) -> Vec<f32> {
    signature(&ranks(&b.iter().map(|v| *v as f32).collect::<Vec<_>>()))
}

/// Candidate of a shot: latest version (highest number, then newest) of its first department in `DEPTS`.
fn candidate(name: &str, path: &Path) -> Option<Candidate> {
    let mut shot = Shot { name: name.into(), path: path.to_path_buf(), ..Default::default() };
    scanner::scan_shot(&mut shot);
    let depth = crate::pipeline::current().version_depth;
    for want in DEPTS {
        let Some(d) = shot.departments.iter().find(|d| d.name.eq_ignore_ascii_case(want)) else { continue };
        let mut versions: Vec<_> = d.versions.iter().collect();
        versions
            .sort_by(|a, b| (b.number, b.mtime).partial_cmp(&(a.number, a.mtime)).unwrap_or(std::cmp::Ordering::Equal));
        for v in versions {
            let mut v = v.clone();
            let scan = scanner::scan_version_path(&v.path, depth);
            scanner::apply_scan(&mut v, scan);
            if let Some(seq) = v.best_sequence("EXR") {
                return Some(Candidate {
                    shot: name.into(),
                    dept: d.name.clone(),
                    version: v.number,
                    seq,
                    sigs: Mutex::new(HashMap::new()),
                });
            }
        }
    }
    None
}

/// Runs `f` on each item on a few threads (a quarter of the cores: the cache readers keep the rest).
fn parallel<T: Sync>(items: &[T], cancel: &AtomicBool, f: impl Fn(&T) + Sync) {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let workers = (cores / 4).clamp(1, 4);
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() || cancel.load(Ordering::Relaxed) {
                    break;
                }
                f(&items[i]);
            });
        }
    });
}

/// Finds the project shot of each part of the edit.
/// `thumbs`: grey thumbnails of the edit's images (index 0 = frame 1); `cuts`: first frame of each new shot;
/// `count`: images in the edit; `shots`: project shots (name, folder).
pub fn find(
    thumbs: &[Vec<u8>],
    cuts: &[i64],
    count: i64,
    shots: Vec<(String, PathBuf)>,
    progress: &(dyn Fn(f32) + Sync),
    cancel: &AtomicBool,
) -> Vec<ShotMatch> {
    find_with(thumbs, cuts, count, shots, progress, cancel, &SigCache::load())
}

fn find_with(
    thumbs: &[Vec<u8>],
    cuts: &[i64],
    count: i64,
    shots: Vec<(String, PathBuf)>,
    progress: &(dyn Fn(f32) + Sync),
    cancel: &AtomicBool,
    cache: &SigCache,
) -> Vec<ShotMatch> {
    if thumbs.is_empty() || shots.is_empty() {
        return vec![];
    }
    let edit: Vec<Vec<f32>> = thumbs.iter().map(|t| bytes_sig(t)).collect();
    // 1. candidates (folder scans)
    let found: Mutex<Vec<Candidate>> = Mutex::new(vec![]);
    let done = AtomicUsize::new(0);
    let total = shots.len() as f32;
    parallel(&shots, cancel, |(name, path)| {
        if let Some(c) = candidate(name, path) {
            found.lock().push(c);
        }
        progress(0.2 * done.fetch_add(1, Ordering::Relaxed) as f32 / total);
    });
    let mut cands = found.into_inner();
    cands.sort_by(|a, b| a.shot.cmp(&b.shot));
    // 2. coarse index: one image in STEP (movies: all their images, read in one go)
    let done = AtomicUsize::new(0);
    let total = cands.len().max(1) as f32;
    parallel(&cands, cancel, |c| {
        match c.seq.kind {
            SeqKind::Movie => {
                let sigs: HashMap<i64, Vec<f32>> = movie_thumbs(&c.seq.movie_path, cancel)
                    .iter()
                    .enumerate()
                    .map(|(i, t)| (i as i64 + 1, bytes_sig(t)))
                    .collect();
                *c.sigs.lock() = sigs;
            }
            SeqKind::Images => {
                let frames = c.frames();
                for (i, f) in frames.iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    if i as i64 % STEP == 0 || i + 1 == frames.len() {
                        c.sig(*f, cache);
                    }
                }
            }
        }
        progress(0.2 + 0.5 * done.fetch_add(1, Ordering::Relaxed) as f32 / total);
    });
    cache.save();
    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }
    // 3. each part of the edit
    let mut bounds: Vec<i64> = vec![1];
    bounds.extend(cuts.iter().copied().filter(|c| *c > 1 && *c <= count));
    bounds.push(count + 1);
    let parts: Vec<(i64, i64)> = bounds.windows(2).map(|w| (w[0], w[1] - 1)).filter(|(a, b)| b >= a).collect();
    let mut out = vec![];
    for (i, (start, end)) in parts.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return vec![];
        }
        if let Some(m) = match_part(&edit, *start, *end, &cands, cache) {
            out.push(m);
        }
        progress(0.7 + 0.3 * (i + 1) as f32 / parts.len() as f32);
    }
    cache.save();
    out
}

/// Edit frames compared for a part: up to 5, spread inside it, away from its first and last image
/// (a dissolve or a flash at the cut).
fn probes(start: i64, end: i64) -> Vec<i64> {
    let (a, b) = if end - start >= 4 { (start + 1, end - 1) } else { (start, end) };
    let n = (b - a + 1).min(5);
    let mut v: Vec<i64> = (0..n).map(|k| a + (b - a) * k / (n - 1).max(1)).collect();
    v.dedup();
    v
}

fn match_part(edit: &[Vec<f32>], start: i64, end: i64, cands: &[Candidate], cache: &SigCache) -> Option<ShotMatch> {
    let esig = |f: i64| edit.get((f - 1) as usize).filter(|s| !s.is_empty());
    let probes: Vec<i64> = probes(start, end).into_iter().filter(|f| esig(*f).is_some()).collect();
    if probes.is_empty() {
        return None;
    }
    // best (score, probe, frame) of each candidate on its coarse index
    let mut best: Vec<(f32, usize, i64, i64)> = vec![];
    for (ci, c) in cands.iter().enumerate() {
        let sigs = c.sigs.lock();
        let mut b = (f32::MIN, 0, 0);
        for p in &probes {
            let e = esig(*p).unwrap();
            for (f, s) in sigs.iter() {
                let r = corr(e, s);
                if r > b.0 {
                    b = (r, *p, *f);
                }
            }
        }
        if b.0 > f32::MIN {
            best.push((b.0, ci, b.1, b.2));
        }
    }
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (score, ci, probe, frame) = *best.first()?;
    let c = &cands[ci];
    let other = best.iter().find(|b| cands[b.1].shot != c.shot).map(|b| b.0).unwrap_or(0.0);
    if score < MIN_SCORE || score - other < MIN_LEAD {
        return None;
    }
    // exact offset: the probe against the frames around the coarse match, then the best offsets checked with
    // the other probes (a still shot matches several frames)
    let e = esig(probe).unwrap();
    let mut offsets: Vec<(f32, i64)> =
        (frame - STEP..=frame + STEP).filter_map(|f| c.sig(f, cache).map(|s| (corr(e, &s), f - probe))).collect();
    offsets.sort_by(|a, b| b.0.total_cmp(&a.0));
    offsets.truncate(5);
    // checked on every image of the part (48 at most, spread): near-still shots differ only a little per frame,
    // less than the encoding noise of one image
    let span = end - start;
    let n = span.min(47);
    let checks: Vec<i64> = (0..=n).map(|k| start + span * k / n.max(1)).filter(|f| esig(*f).is_some()).collect();
    let mut pick: Option<(f32, i64)> = None;
    for (_, off) in offsets {
        let rs: Vec<f32> =
            checks.iter().filter_map(|p| c.sig(p + off, cache).map(|s| corr(esig(*p).unwrap(), &s))).collect();
        if rs.is_empty() {
            continue;
        }
        let mean = rs.iter().sum::<f32>() / rs.len() as f32;
        if pick.is_none_or(|(m, _)| mean > m) {
            pick = Some((mean, off));
        }
    }
    let (mean, off) = pick?;
    if mean < MIN_SCORE {
        return None;
    }
    Some(ShotMatch {
        start,
        end,
        shot: c.shot.clone(),
        dept: c.dept.clone(),
        version: c.version,
        cut_in: start + off,
        cut_out: end + off,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A smooth random-looking image (deterministic), one per seed.
    fn image(seed: u32, shift: usize) -> Vec<f32> {
        (0..N)
            .map(|i| {
                let (x, y) = ((i % TW + shift) as f32, (i / TW) as f32);
                let s = seed as f32;
                (x * 0.3 + s).sin() * (y * 0.4 + s * 1.7).cos() + (x * 0.11 * s).cos() * 0.5
            })
            .collect()
    }

    /// Ranks don't care about the encoding: a linear image and its tone-mapped, gamma-encoded video match.
    #[test]
    fn rank_correlation_ignores_tone_mapping() {
        let lin: Vec<f32> = image(3, 0).iter().map(|v| (v + 2.0).powf(3.0)).collect();
        let video: Vec<f32> = lin.iter().map(|v| (v / (v + 4.0)).powf(1.0 / 2.4) * 255.0).collect();
        let (a, b) = (signature(&ranks(&lin)), signature(&ranks(&video)));
        assert!(corr(&a, &b) > 0.999);
        let other = signature(&ranks(&image(7, 0)));
        assert!(corr(&a, &other) < 0.5);
    }

    #[test]
    fn flat_image_matches_nothing() {
        let s = signature(&ranks(&[0.0; N]));
        assert!(s.is_empty());
        assert_eq!(corr(&s, &signature(&ranks(&image(1, 0)))), 0.0);
    }

    #[test]
    fn ties_share_their_rank() {
        assert_eq!(ranks(&[5.0, 1.0, 5.0, 3.0]), vec![5, 0, 5, 2]);
    }

    #[test]
    fn probes_avoid_the_cut_frames() {
        assert_eq!(probes(10, 30), vec![11, 15, 20, 24, 29]);
        assert_eq!(probes(1, 2), vec![1, 2]);
        assert_eq!(probes(5, 5), vec![5]);
    }

    /// Edit made of two shots (a pan in each, used from frame 1010 and 1003): both are found with their range.
    #[test]
    fn finds_shot_and_range() {
        // a shot = frames 1001..1060, each frame the image shifted by one more cell (a pan)
        let shot = |name: &str, seed: u32| Candidate {
            shot: name.into(),
            dept: "compositing".into(),
            version: 4,
            seq: Arc::new(Sequence::movie(PathBuf::new(), PathBuf::new())),
            sigs: Mutex::new(
                (1001..=1060).map(|f| (f, signature(&ranks(&image(seed, (f - 1001) as usize))))).collect(),
            ),
        };
        let cands = vec![shot("0010", 2), shot("0020", 5)];
        // edit: 20 frames of 0020 from 1010, then 15 frames of 0010 from 1003
        let mut edit: Vec<Vec<f32>> = (0..20).map(|k| signature(&ranks(&image(5, 9 + k)))).collect();
        edit.extend((0..15).map(|k| signature(&ranks(&image(2, 2 + k)))));
        let cache =
            SigCache { file: PathBuf::new(), data: Mutex::new(SigFile::default()), dirty: AtomicBool::new(false) };
        let m1 = match_part(&edit, 1, 20, &cands, &cache).unwrap();
        assert_eq!((m1.shot.as_str(), m1.cut_in, m1.cut_out), ("0020", 1010, 1029));
        let m2 = match_part(&edit, 21, 35, &cands, &cache).unwrap();
        assert_eq!((m2.shot.as_str(), m2.cut_in, m2.cut_out), ("0010", 1003, 1017));
        assert_eq!(m2.label(), "0010 · compositing v004 · 1003-1017");
        // an image from no shot: nothing
        let stranger: Vec<Vec<f32>> = (0..10).map(|_| signature(&ranks(&image(11, 0)))).collect();
        assert!(match_part(&stranger, 1, 10, &cands, &cache).is_none());
    }

    /// End to end with ffmpeg (skipped when it isn't installed): a project of two PNG shots, an edit made of
    /// parts of them, graded and encoded in H.264; scene detection then shot matching find both parts.
    #[test]
    fn finds_shots_of_a_real_edit() {
        if crate::movie::tool("ffmpeg").is_none() {
            return;
        }
        let ff = |args: &[&str]| {
            crate::movie::command_pub("ffmpeg")
                .args(["-v", "error", "-y"])
                .args(args)
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        };
        let dir = std::env::temp_dir().join(format!("cm_shotmatch_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("project");
        let mut shots = vec![];
        for (shot, src) in [("0010", "testsrc2=s=320x180:r=25"), ("0020", "mandelbrot=s=320x180:r=25")] {
            let name = format!("{shot}-compositing-main_v003");
            let d = root.join("WORK/shots").join(shot).join("images/compositing").join(&name);
            std::fs::create_dir_all(&d).unwrap();
            let pat = d.join(format!("{name}.%d.png"));
            assert!(ff(&["-f", "lavfi", "-i", src, "-frames:v", "48", "-start_number", "1001", pat.to_str().unwrap()]));
            shots.push((shot.to_string(), root.join("WORK/shots").join(shot)));
        }
        let seq = |shot: &str| {
            root.join("WORK/shots")
                .join(shot)
                .join(format!("images/compositing/{shot}-compositing-main_v003/{shot}-compositing-main_v003.%d.png"))
        };
        // edit: 0020 frames 1010-1029, then 0010 frames 1005-1024, graded
        let edit = dir.join("edit.mp4");
        let (s20, s10) = (seq("0020"), seq("0010"));
        assert!(ff(&[
            "-start_number", "1010", "-i", s20.to_str().unwrap(), "-start_number", "1005", "-i", s10.to_str().unwrap(),
            "-filter_complex", "[0]trim=end_frame=20,setpts=PTS-STARTPTS[a];[1]trim=end_frame=20,setpts=PTS-STARTPTS[b];[a][b]concat=n=2:v=1,eq=contrast=1.2:gamma=0.8:saturation=0.7,format=yuv420p[v]",
            "-map", "[v]", "-r", "25", edit.to_str().unwrap(),
        ]));
        let info = crate::movie::probe(&edit).unwrap();
        let (scores, thumbs) = crate::scenes::scores_pub(&edit, info.count, true).unwrap();
        let cuts = crate::scenes::detect(&scores);
        assert_eq!(cuts, vec![21]);
        let cache = SigCache {
            file: dir.join("index.json"),
            data: Mutex::new(SigFile::default()),
            dirty: AtomicBool::new(false),
        };
        let m = find_with(&thumbs, &cuts, scores.len() as i64, shots, &|_| {}, &AtomicBool::new(false), &cache);
        let got: Vec<(i64, i64, &str, i64, i64, i64)> =
            m.iter().map(|m| (m.start, m.end, m.shot.as_str(), m.version, m.cut_in, m.cut_out)).collect();
        assert_eq!(got, vec![(1, 20, "0020", 3, 1010, 1029), (21, 40, "0010", 3, 1005, 1024)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
