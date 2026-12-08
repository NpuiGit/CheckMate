//! Dev builds: the Windows exe built for every PR that carries the "dev-build" label
//! (`.github/workflows/dev-build.yml` workflow), published as file `checkmate-dev-pr<N>.zip` of the GitHub
//! `dev-builds` pre-release; the file's label gives the branch and commit: "feat/x @ <sha>".
//!
//! CheckMate reads this release (public API, no token), downloads the chosen build to `%LOCALAPPDATA%\CheckMate\dev\pr<N>\` and runs it **next to** the
//! installed version, which is never modified. The dev build uses the ffmpeg of the version that launched it
//! (`CHECKMATE_FFMPEG_DIR` variable, read by `movie::tool_path`).

use crate::updater::{self, Expected};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// tag of the pre-release that carries the dev builds
const RELEASE_TAG: &str = "dev-builds";
const ASSET_PREFIX: &str = "checkmate-dev-pr";
/// file written next to the downloaded exe: which build it comes from (name kept from the first versions)
const LOCAL_INFO: &str = "artifact.json";
pub const EXE_NAME: &str = if cfg!(windows) { "checkmate.exe" } else { "checkmate" };

// ====================================================================== current build

/// This build, if it was built by the Dev build workflow (variables read at compile time).
pub struct CurrentDev {
    pub branch: &'static str,
    pub sha: &'static str,
    pub pr: &'static str,
}

pub fn current() -> Option<CurrentDev> {
    Some(CurrentDev {
        branch: option_env!("CHECKMATE_DEV_BRANCH").filter(|s| !s.is_empty())?,
        sha: option_env!("CHECKMATE_DEV_SHA").unwrap_or(""),
        pr: option_env!("CHECKMATE_DEV_PR").unwrap_or(""),
    })
}

/// "feat/x @ a1b2c3d (PR #12)", for the window title and the Dev builds window.
pub fn current_label() -> Option<String> {
    let c = current()?;
    let mut s = format!("{} @ {}", c.branch, short_sha(c.sha));
    if !c.pr.is_empty() {
        s.push_str(&format!(" (PR #{})", c.pr));
    }
    Some(s)
}

pub fn short_sha(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

// ====================================================================== build list

#[derive(Clone, Debug, PartialEq)]
pub struct DevBuild {
    /// file identifier in the release: changes with every new build of the PR
    pub asset_id: u64,
    pub pr: u64,
    pub branch: String,
    pub sha: String,
    /// build date, ISO 8601 UTC ("2026-12-08T09:33:00Z")
    pub created_at: String,
    pub size: u64,
    pub download_url: String,
    pub sha256: Option<String>,
}

/// Reads the `GET /repos/…/releases/tags/dev-builds` response: one build per PR (a file name is unique
/// within a release), newest first.
pub fn parse_release(json: &Value) -> Vec<DevBuild> {
    let mut list = Vec::new();
    for a in json["assets"].as_array().into_iter().flatten() {
        let Some(pr) = a["name"]
            .as_str()
            .and_then(|n| n.strip_prefix(ASSET_PREFIX))
            .and_then(|n| n.strip_suffix(".zip"))
            .and_then(|n| n.parse().ok())
        else {
            continue;
        };
        let (Some(id), Some(url)) = (a["id"].as_u64(), a["browser_download_url"].as_str()) else {
            continue;
        };
        let (branch, sha) = a["label"].as_str().and_then(|l| l.split_once(" @ ")).unwrap_or(("?", ""));
        list.push(DevBuild {
            asset_id: id,
            pr,
            branch: branch.trim().to_string(),
            sha: sha.trim().to_string(),
            created_at: a["updated_at"].as_str().unwrap_or("").to_string(),
            size: a["size"].as_u64().unwrap_or(0),
            download_url: url.to_string(),
            sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|h| h.to_ascii_lowercase()),
        });
    }
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.pr.cmp(&a.pr)));
    list
}

fn fetch_list() -> Result<Vec<DevBuild>, String> {
    let url = format!("https://api.github.com/repos/{}/releases/tags/{RELEASE_TAG}", updater::REPO);
    // no dev-builds release yet: no builds
    Ok(updater::get_json(&url)?.map(|json| parse_release(&json)).unwrap_or_default())
}

// ====================================================================== local copies

/// Folder of downloaded dev builds.
pub fn root_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(d) => PathBuf::from(d).join("CheckMate").join("dev"),
        None => crate::annotations::data_dir().join("dev"),
    }
}

fn pr_dir(pr: u64) -> PathBuf {
    root_dir().join(format!("pr{pr}"))
}

/// Local copy of a dev build.
#[derive(Clone, Debug)]
pub struct LocalBuild {
    pub pr: u64,
    /// `asset_id` of the downloaded build (0: unknown, copy from an older CheckMate version)
    pub asset_id: u64,
    pub branch: String,
    pub sha: String,
    pub dir: PathBuf,
}

/// Dev builds present on this machine.
pub fn local_builds() -> Vec<LocalBuild> {
    let Ok(rd) = std::fs::read_dir(root_dir()) else { return Vec::new() };
    let mut v: Vec<LocalBuild> = rd
        .flatten()
        .filter_map(|e| {
            let pr = e.file_name().to_str()?.strip_prefix("pr")?.parse().ok()?;
            let dir = e.path();
            if !dir.join(EXE_NAME).is_file() {
                return None;
            }
            let info: Value = std::fs::read_to_string(dir.join(LOCAL_INFO))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            Some(LocalBuild {
                pr,
                asset_id: info["asset_id"].as_u64().unwrap_or(0),
                branch: info["branch"].as_str().unwrap_or("?").to_string(),
                sha: info["sha"].as_str().unwrap_or("").to_string(),
                dir,
            })
        })
        .collect();
    v.sort_by_key(|b| std::cmp::Reverse(b.pr));
    v
}

/// Deletes the local copy of a dev build.
pub fn delete_local(pr: u64) -> Result<(), String> {
    std::fs::remove_dir_all(pr_dir(pr)).map_err(|_| {
        crate::tf!(
            "Impossible d'effacer le build de la PR #{pr} : fermez-le d'abord.",
            "Cannot delete the build of PR #{pr}: close it first."
        )
    })
}

/// Downloads the build, unzips it into `dev\pr<N>\` (replacing the old copy) and returns its folder.
fn download(build: &DevBuild, progress: impl FnMut(u64)) -> Result<PathBuf, String> {
    let root = root_dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let zip_path = root.join(format!("pr{}.zip", build.pr));
    let expected = Expected { sha256: build.sha256.clone(), size: 0 };
    updater::download_to(&build.download_url, "application/octet-stream", &zip_path, &expected, progress)?;

    // unzip next to it, then swap the folders: a half-written copy is never launched
    let tmp = root.join(format!("pr{}.new", build.pr));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let res = extract(&zip_path, &tmp);
    let _ = std::fs::remove_file(&zip_path);
    res?;
    let info = serde_json::json!({ "asset_id": build.asset_id, "branch": build.branch, "sha": build.sha, "created_at": build.created_at });
    std::fs::write(tmp.join(LOCAL_INFO), info.to_string()).map_err(|e| e.to_string())?;

    let dir = pr_dir(build.pr);
    if dir.exists() && std::fs::remove_dir_all(&dir).is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(crate::tf!(
            "Le build de la PR #{} est ouvert : fermez-le, puis recommencez.",
            "The build of PR #{} is running: close it, then try again.",
            build.pr
        ));
    }
    std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Extracts the exe and `dev-build.json` from the archive (nothing else, and never outside `dest`).
fn extract(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z =
        zip::ZipArchive::new(f).map_err(|e| crate::tf!("Archive illisible : {e}", "Unreadable archive: {e}"))?;
    let mut found = false;
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let full = entry.name().map_err(|e| e.to_string())?.to_string();
        let name = full.rsplit(['/', '\\']).next().unwrap_or("").to_ascii_lowercase();
        let target = match name.as_str() {
            "checkmate.exe" | "checkmate" => {
                found = true;
                dest.join(EXE_NAME)
            }
            "dev-build.json" => dest.join("dev-build.json"),
            _ => continue,
        };
        let mut out = std::fs::File::create(&target).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    if found {
        Ok(())
    } else {
        Err(crate::i18n::tr("Pas d'exe dans l'archive du build de dev.").into())
    }
}

/// Runs the local copy, next to the current version, with its ffmpeg.
pub fn launch(dir: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(dir.join(EXE_NAME));
    cmd.current_dir(dir);
    // this version's ffmpeg (or the one we received, if this is already a dev build)
    let ffmpeg = crate::movie::tool_path("ffmpeg");
    if let Some(d) = ffmpeg.parent().filter(|d| ffmpeg.is_absolute() && d.is_dir()) {
        cmd.env(crate::movie::FFMPEG_DIR_VAR, d);
    }
    cmd.spawn().map(|_| ()).map_err(|e| crate::tf!("Lancement du build de dev : {e}", "Starting the dev build: {e}"))
}

// ====================================================================== shared state

#[derive(Clone, Debug, Default)]
pub enum ListState {
    #[default]
    Idle,
    Loading,
    Loaded(Vec<DevBuild>),
    Error(String),
}

#[derive(Clone, Debug)]
pub enum Job {
    Downloading { received: u64 },
    Error(String),
}

#[derive(Default)]
struct Shared {
    list: ListState,
    /// downloads in progress or failed, per PR number
    jobs: HashMap<u64, Job>,
    /// local copies, re-read after each download or deletion
    local: Vec<LocalBuild>,
}

#[derive(Default)]
pub struct DevBuilds {
    shared: Arc<Mutex<Shared>>,
    pub window_open: bool,
}

impl DevBuilds {
    pub fn list(&self) -> ListState {
        self.shared.lock().list.clone()
    }
    pub fn job(&self, pr: u64) -> Option<Job> {
        self.shared.lock().jobs.get(&pr).cloned()
    }
    pub fn local(&self) -> Vec<LocalBuild> {
        self.shared.lock().local.clone()
    }
    pub fn refresh_local(&self) {
        self.shared.lock().local = local_builds();
    }

    /// Reloads the build list from GitHub, in the background.
    pub fn refresh(&self, ctx: &egui::Context) {
        {
            let mut s = self.shared.lock();
            if matches!(s.list, ListState::Loading) {
                return;
            }
            s.list = ListState::Loading;
        }
        self.refresh_local();
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("dev-builds-list".into())
            .spawn(move || {
                let res = fetch_list();
                shared.lock().list = match res {
                    Ok(v) => ListState::Loaded(v),
                    Err(e) => ListState::Error(e),
                };
                ctx.request_repaint();
            })
            .ok();
    }

    /// Downloads the build (if it isn't already up to date on the machine) then runs it.
    pub fn download_and_launch(&self, ctx: &egui::Context, build: DevBuild) {
        {
            let mut s = self.shared.lock();
            if matches!(s.jobs.get(&build.pr), Some(Job::Downloading { .. })) {
                return;
            }
            s.jobs.insert(build.pr, Job::Downloading { received: 0 });
        }
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("dev-build-download".into())
            .spawn(move || {
                let pr = build.pr;
                let res = download(&build, |received| {
                    if let Some(Job::Downloading { received: r }) = shared.lock().jobs.get_mut(&pr) {
                        *r = received;
                    }
                    ctx.request_repaint();
                })
                .and_then(|dir| launch(&dir));
                let mut s = shared.lock();
                match res {
                    Ok(()) => {
                        s.jobs.remove(&pr);
                    }
                    Err(e) => {
                        s.jobs.insert(pr, Job::Error(e));
                    }
                }
                s.local = local_builds();
                ctx.request_repaint();
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(id: u64, name: &str, label: &str, date: &str) -> Value {
        serde_json::json!({
            "id": id, "name": name, "label": label, "size": 1000 + id, "updated_at": date,
            "browser_download_url": format!("https://github.com/x/y/releases/download/dev-builds/{name}"),
            "digest": "sha256:ABC"
        })
    }

    #[test]
    fn release_assets() {
        let json = serde_json::json!({ "tag_name": "dev-builds", "assets": [
            asset(1, "checkmate-dev-pr15.zip", "fix/b @ 0123456789abcdef", "2026-12-02T10:00:00Z"),
            asset(2, "checkmate-dev-pr12.zip", "feat/a @ fedcba9876543210", "2026-12-03T10:00:00Z"),
            asset(3, "checkmate-dev-pr16.zip", "", "2026-12-01T10:00:00Z"),
            asset(4, "CheckMate_v0.5.3_Setup.exe", "", "2026-12-05T10:00:00Z"),
            asset(5, "checkmate-dev-prX.zip", "feat/d @ 00", "2026-12-05T10:00:00Z"),
            asset(6, "checkmate-dev-pr17", "feat/e @ 00", "2026-12-05T10:00:00Z"),
        ]});
        let v = parse_release(&json);
        assert_eq!(v.len(), 3);
        assert_eq!(
            (v[0].pr, v[0].asset_id, v[0].branch.as_str(), v[0].sha.as_str()),
            (12, 2, "feat/a", "fedcba9876543210")
        );
        assert_eq!((v[1].pr, v[1].asset_id), (15, 1));
        // file without a label: unknown branch
        assert_eq!((v[2].pr, v[2].branch.as_str(), v[2].sha.as_str()), (16, "?", ""));
        assert_eq!(v[0].sha256.as_deref(), Some("abc"));
        assert_eq!(v[0].size, 1002);
        assert_eq!(v[0].download_url, "https://github.com/x/y/releases/download/dev-builds/checkmate-dev-pr12.zip");
        assert!(parse_release(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn extract_only_expected_files() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("checkmate-dev-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("out")).unwrap();
        let zip_path = dir.join("a.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in
            [("checkmate.exe", "EXE"), ("dev-build.json", "{}"), ("../evil.txt", "x"), ("autre.txt", "y")]
        {
            w.start_file(name, opts).unwrap();
            w.write_all(data.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        extract(&zip_path, &dir.join("out")).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("out").join(EXE_NAME)).unwrap(), "EXE");
        assert!(dir.join("out").join("dev-build.json").is_file());
        assert!(!dir.join("evil.txt").exists());
        assert_eq!(std::fs::read_dir(dir.join("out")).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
