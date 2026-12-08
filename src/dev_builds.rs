//! Builds de dev : l'exe Windows compilé pour chaque PR qui porte l'étiquette « dev-build »
//! (workflow `.github/workflows/dev-build.yml`, artefact `checkmate-dev-pr<N>`).
//!
//! CheckMate liste ces artefacts (API Actions, même jeton que les mises à jour, droit « Actions : lecture »),
//! télécharge celui choisi dans `%LOCALAPPDATA%\CheckMate\dev\pr<N>\` et le lance **à côté** de la version
//! installée, qui n'est jamais modifiée. Le build de dev se sert du ffmpeg de la version qui l'a lancé
//! (variable `CHECKMATE_FFMPEG_DIR`, lue par `movie::tool_path`).

use crate::updater::{self, Expected};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ARTIFACT_PREFIX: &str = "checkmate-dev-pr";
/// fichier écrit à côté de l'exe téléchargé : quel artefact il vient de remplacer
const LOCAL_INFO: &str = "artifact.json";
pub const EXE_NAME: &str = if cfg!(windows) { "checkmate.exe" } else { "checkmate" };

// ====================================================================== build en cours

/// Ce build-ci, s'il a été compilé par le workflow Dev build (variables lues à la compilation).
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

/// « feat/x @ a1b2c3d (PR #12) », pour le titre de la fenêtre et la fenêtre Builds de dev.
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

// ====================================================================== liste des artefacts

#[derive(Clone, Debug, PartialEq)]
pub struct DevBuild {
    pub artifact_id: u64,
    pub pr: u64,
    pub branch: String,
    pub sha: String,
    /// date de l'artefact, ISO 8601 UTC (« 2026-12-08T09:33:00Z »)
    pub created_at: String,
    pub size: u64,
    pub download_url: String,
    pub sha256: Option<String>,
}

/// Lit la réponse de `GET /repos/…/actions/artifacts` : un build par PR (le plus récent), sans les expirés,
/// du plus récent au plus ancien.
pub fn parse_artifacts(json: &Value) -> Vec<DevBuild> {
    let mut by_pr: HashMap<u64, DevBuild> = HashMap::new();
    for a in json["artifacts"].as_array().into_iter().flatten() {
        if a["expired"].as_bool().unwrap_or(false) {
            continue;
        }
        let Some(pr) = a["name"].as_str().and_then(|n| n.strip_prefix(ARTIFACT_PREFIX)).and_then(|n| n.parse().ok())
        else {
            continue;
        };
        let (Some(id), Some(url)) = (a["id"].as_u64(), a["archive_download_url"].as_str()) else {
            continue;
        };
        let build = DevBuild {
            artifact_id: id,
            pr,
            branch: a["workflow_run"]["head_branch"].as_str().unwrap_or("?").to_string(),
            sha: a["workflow_run"]["head_sha"].as_str().unwrap_or("").to_string(),
            created_at: a["created_at"].as_str().unwrap_or("").to_string(),
            size: a["size_in_bytes"].as_u64().unwrap_or(0),
            download_url: url.to_string(),
            sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|h| h.to_ascii_lowercase()),
        };
        match by_pr.get(&pr) {
            Some(b) if b.created_at >= build.created_at => {}
            _ => {
                by_pr.insert(pr, build);
            }
        }
    }
    let mut list: Vec<DevBuild> = by_pr.into_values().collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.pr.cmp(&a.pr)));
    list
}

fn fetch_list() -> Result<Vec<DevBuild>, String> {
    let mut all = Vec::new();
    // 100 artefacts par page ; trois pages suffisent largement (14 jours de rétention)
    for page in 1..=3 {
        let url = format!("https://api.github.com/repos/{}/actions/artifacts?per_page=100&page={page}", updater::REPO);
        let text = updater::request(&url, "application/vnd.github+json")?
            .body_mut()
            .read_to_string()
            .map_err(|e| crate::tf!("Lecture de la réponse de GitHub : {e}", "Reading GitHub's response: {e}"))?;
        let json: Value = serde_json::from_str(&text).map_err(|e| format!("JSON : {e}"))?;
        let n = json["artifacts"].as_array().map_or(0, |a| a.len());
        all.extend(json["artifacts"].as_array().cloned().unwrap_or_default());
        if n < 100 {
            break;
        }
    }
    Ok(parse_artifacts(&serde_json::json!({ "artifacts": all })))
}

// ====================================================================== copies locales

/// Dossier des builds de dev téléchargés.
pub fn root_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(d) => PathBuf::from(d).join("CheckMate").join("dev"),
        None => crate::annotations::data_dir().join("dev"),
    }
}

fn pr_dir(pr: u64) -> PathBuf {
    root_dir().join(format!("pr{pr}"))
}

/// Copie locale d'un build de dev.
#[derive(Clone, Debug)]
pub struct LocalBuild {
    pub pr: u64,
    pub artifact_id: u64,
    pub branch: String,
    pub sha: String,
    pub dir: PathBuf,
}

/// Builds de dev présents sur ce poste.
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
                artifact_id: info["artifact_id"].as_u64().unwrap_or(0),
                branch: info["branch"].as_str().unwrap_or("?").to_string(),
                sha: info["sha"].as_str().unwrap_or("").to_string(),
                dir,
            })
        })
        .collect();
    v.sort_by_key(|b| std::cmp::Reverse(b.pr));
    v
}

/// Efface la copie locale d'un build de dev.
pub fn delete_local(pr: u64) -> Result<(), String> {
    std::fs::remove_dir_all(pr_dir(pr)).map_err(|_| {
        crate::tf!(
            "Impossible d'effacer le build de la PR #{pr} : fermez-le d'abord.",
            "Cannot delete the build of PR #{pr}: close it first."
        )
    })
}

/// Télécharge le build, le décompresse dans `dev\pr<N>\` (en remplaçant l'ancienne copie) et rend son dossier.
fn download(build: &DevBuild, progress: impl FnMut(u64)) -> Result<PathBuf, String> {
    let root = root_dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let zip_path = root.join(format!("pr{}.zip", build.pr));
    let expected = Expected { sha256: build.sha256.clone(), size: 0 };
    updater::download_to(&build.download_url, "application/vnd.github+json", &zip_path, &expected, progress)?;

    // décompression à côté, puis échange des dossiers : une copie à moitié écrite n'est jamais lancée
    let tmp = root.join(format!("pr{}.new", build.pr));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let res = extract(&zip_path, &tmp);
    let _ = std::fs::remove_file(&zip_path);
    res?;
    let info = serde_json::json!({ "artifact_id": build.artifact_id, "branch": build.branch, "sha": build.sha, "created_at": build.created_at });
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

/// Extrait l'exe et `dev-build.json` de l'archive (rien d'autre, et jamais hors de `dest`).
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

/// Lance la copie locale, à côté de la version en cours, avec le ffmpeg de celle-ci.
pub fn launch(dir: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(dir.join(EXE_NAME));
    cmd.current_dir(dir);
    // le ffmpeg de cette version (ou celui que l'on a reçu, si c'est déjà un build de dev)
    let ffmpeg = crate::movie::tool_path("ffmpeg");
    if let Some(d) = ffmpeg.parent().filter(|d| ffmpeg.is_absolute() && d.is_dir()) {
        cmd.env(crate::movie::FFMPEG_DIR_VAR, d);
    }
    cmd.spawn().map(|_| ()).map_err(|e| crate::tf!("Lancement du build de dev : {e}", "Starting the dev build: {e}"))
}

// ====================================================================== état partagé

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
    /// téléchargements en cours ou en erreur, par numéro de PR
    jobs: HashMap<u64, Job>,
    /// copies locales, relues après chaque téléchargement ou suppression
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

    /// Relit la liste des builds sur GitHub, en tâche de fond.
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

    /// Télécharge le build (s'il n'est pas déjà à jour sur le poste) puis le lance.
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

    fn artifact(id: u64, name: &str, branch: &str, date: &str, expired: bool) -> Value {
        serde_json::json!({
            "id": id, "name": name, "expired": expired, "size_in_bytes": 1000 + id, "created_at": date,
            "archive_download_url": format!("https://api.github.com/repos/x/y/actions/artifacts/{id}/zip"),
            "digest": "sha256:ABC",
            "workflow_run": { "head_branch": branch, "head_sha": "0123456789abcdef" }
        })
    }

    #[test]
    fn artifact_list() {
        let json = serde_json::json!({ "artifacts": [
            artifact(1, "checkmate-dev-pr12", "feat/a", "2026-12-01T10:00:00Z", false),
            artifact(2, "checkmate-dev-pr12", "feat/a", "2026-12-03T10:00:00Z", false),
            artifact(3, "checkmate-dev-pr15", "fix/b", "2026-12-02T10:00:00Z", false),
            artifact(4, "checkmate-dev-pr16", "fix/c", "2026-12-04T10:00:00Z", true),
            artifact(5, "CheckMate-exe-abc", "main", "2026-12-05T10:00:00Z", false),
            artifact(6, "checkmate-dev-prX", "feat/d", "2026-12-05T10:00:00Z", false),
        ]});
        let v = parse_artifacts(&json);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].pr, v[0].artifact_id, v[0].branch.as_str()), (12, 2, "feat/a"));
        assert_eq!((v[1].pr, v[1].artifact_id), (15, 3));
        assert_eq!(v[0].sha256.as_deref(), Some("abc"));
        assert_eq!(v[0].size, 1002);
        assert!(parse_artifacts(&serde_json::json!({})).is_empty());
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
