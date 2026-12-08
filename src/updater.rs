//! Mises à jour depuis les Releases GitHub du dépôt.
//!
//! Le dépôt est public : l'API est lue sans jeton (60 requêtes par heure et par adresse IP, largement assez pour
//! une recherche au lancement). Les anciennes versions rangeaient un jeton personnel : `forget_legacy_token`
//! l'efface.
//!
//! Tout le réseau passe par des tâches de fond : l'interface lit l'état partagé (`Etat`) à chaque image.
//! L'installation lance l'installateur NSIS en silencieux (`/S /RELAUNCH /D=dossier`), puis ferme CheckMate :
//! l'installateur attend la fermeture, remplace les fichiers et relance l'application.

use parking_lot::Mutex;
use serde_json::Value;
use std::cmp::Ordering;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const REPO: &str = "NpuiGit/CheckMate";
const API: &str = "https://api.github.com";

// ====================================================================== versions

/// Numéro de version « X.Y.Z » ou « X.Y.Z-préversion » (semver : 0.6.0-beta.2 < 0.6.0-rc.1 < 0.6.0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    nums: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let s = s.split('+').next()?; // métadonnées de build : ignorées
        let (base, pre) = match s.split_once('-') {
            Some((b, p)) => (b, p.split('.').map(String::from).collect::<Vec<_>>()),
            None => (s, Vec::new()),
        };
        if pre.iter().any(|p| p.is_empty()) {
            return None;
        }
        let mut nums = [0u64; 3];
        let parts: Vec<&str> = base.split('.').collect();
        if parts.len() != 3 {
            return None;
        }
        for (n, p) in nums.iter_mut().zip(parts) {
            *n = p.parse().ok()?;
        }
        Some(Version { nums, pre })
    }
    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        self.nums.cmp(&o.nums).then_with(|| match (self.pre.is_empty(), o.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&o.pre) {
                    let c = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if c != Ordering::Equal {
                        return c;
                    }
                }
                self.pre.len().cmp(&o.pre.len())
            }
        })
    }
}
impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.nums[0], self.nums[1], self.nums[2])?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

pub fn version_actuelle() -> Version {
    Version::parse(crate::app::VERSION).unwrap_or(Version { nums: [0, 0, 0], pre: Vec::new() })
}

// ====================================================================== releases

/// Une release GitHub qui contient un installateur.
#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    pub title: String,
    pub notes: String,
    pub page: String,
    pub prerelease: bool,
    /// lien public de l'installateur (`browser_download_url`) : hors quota de l'API
    pub asset_url: String,
    pub asset_name: String,
    pub size: u64,
    /// empreinte SHA-256 donnée par GitHub (champ `digest` : « sha256:… »), en hexadécimal minuscule
    pub sha256: Option<String>,
}

/// Choisit, dans la liste rendue par `GET /repos/…/releases`, la release la plus récente qui a un
/// installateur `*_Setup.exe` ; les préversions seulement si `avec_pre`. Les brouillons sont ignorés.
pub fn pick_release(list: &Value, include_pre: bool) -> Option<Release> {
    list.as_array()?
        .iter()
        .filter_map(|r| {
            if r["draft"].as_bool().unwrap_or(false) {
                return None;
            }
            let prerelease = r["prerelease"].as_bool().unwrap_or(false);
            let version = Version::parse(r["tag_name"].as_str()?)?;
            if (prerelease || version.is_prerelease()) && !include_pre {
                return None;
            }
            let asset = r["assets"]
                .as_array()?
                .iter()
                .find(|a| a["name"].as_str().is_some_and(|n| n.to_ascii_lowercase().ends_with("_setup.exe")))?;
            Some(Release {
                title: r["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| format!("CheckMate {version}")),
                version,
                notes: r["body"].as_str().unwrap_or("").replace("\r\n", "\n"),
                page: r["html_url"].as_str().unwrap_or("").to_string(),
                prerelease,
                asset_url: asset["browser_download_url"].as_str()?.to_string(),
                asset_name: asset["name"].as_str()?.to_string(),
                size: asset["size"].as_u64().unwrap_or(0),
                sha256: asset["digest"]
                    .as_str()
                    .and_then(|d| d.strip_prefix("sha256:"))
                    .map(|h| h.to_ascii_lowercase()),
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version))
}

// ====================================================================== état partagé

#[derive(Clone, Debug)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading { release: Release, received: u64 },
    Ready { release: Release, path: PathBuf },
    Error(String),
}

pub struct Updater {
    state: Arc<Mutex<State>>,
    /// fenêtre « Mise à jour » ouverte
    pub window_open: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Updater { state: Arc::new(Mutex::new(State::Idle)), window_open: false }
    }
}

impl Updater {
    pub fn state(&self) -> State {
        self.state.lock().clone()
    }
    pub fn busy(&self) -> bool {
        matches!(*self.state.lock(), State::Checking | State::Downloading { .. })
    }
    /// Version proposée (bouton de la barre de menus), s'il y en a une.
    pub fn offered(&self) -> Option<Version> {
        match &*self.state.lock() {
            State::Available(r) | State::Downloading { release: r, .. } | State::Ready { release: r, .. } => {
                Some(r.version.clone())
            }
            _ => None,
        }
    }

    /// Cherche une version plus récente que celle-ci, en tâche de fond.
    pub fn check(&self, ctx: &egui::Context, include_pre: bool) {
        if self.busy() {
            return;
        }
        *self.state.lock() = State::Checking;
        let state = self.state.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let res = latest_release(include_pre);
                *state.lock() = match res {
                    Ok(Some(r)) if r.version > version_actuelle() => State::Available(r),
                    Ok(_) => State::UpToDate,
                    Err(e) => State::Error(e),
                };
                ctx.request_repaint();
            })
            .ok();
    }

    /// Télécharge l'installateur de la release proposée, en tâche de fond.
    pub fn download(&self, ctx: &egui::Context) {
        let release = match &*self.state.lock() {
            State::Available(r) => r.clone(),
            _ => return,
        };
        *self.state.lock() = State::Downloading { release: release.clone(), received: 0 };
        let state = self.state.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("update-download".into())
            .spawn(move || {
                let res = download_installer(&release, |received| {
                    if let State::Downloading { received: r, .. } = &mut *state.lock() {
                        *r = received;
                    }
                    ctx.request_repaint();
                });
                *state.lock() = match res {
                    Ok(path) => State::Ready { release, path },
                    Err(e) => State::Error(e),
                };
                ctx.request_repaint();
            })
            .ok();
    }
}

// ====================================================================== réseau

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        // certificats du système : les proxys d'entreprise qui inspectent le TLS ont leur autorité dans Windows
        .tls_config(
            TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build(),
        )
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        // pas de délai sur le corps : un installateur de 80 Mo peut être long sur une connexion lente
        .timeout_recv_response(Some(std::time::Duration::from_secs(30)))
        .user_agent(format!("CheckMate/{}", crate::app::VERSION))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Requête GET vers GitHub, sans jeton ; seules les erreurs de réseau sont des erreurs ici.
fn send(url: &str, accept: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    agent()
        .get(url)
        .header("Accept", accept)
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| crate::tf!("GitHub injoignable : {e}", "Cannot reach GitHub: {e}"))
}

/// Message pour un code de réponse en erreur.
fn status_error(status: u16) -> String {
    match status {
        // sans jeton, GitHub limite les requêtes par adresse IP (partagée par tout un studio derrière un proxy)
        403 | 429 => {
            crate::i18n::tr("GitHub limite les requêtes de cette adresse IP pour l'instant : réessayez dans une heure.")
                .into()
        }
        404 => crate::i18n::tr("Introuvable sur GitHub (404).").into(),
        s => crate::tf!("Réponse inattendue de GitHub ({s})", "Unexpected response from GitHub ({s})"),
    }
}

/// Requête GET vers GitHub ; les erreurs sont des messages prêts à afficher.
pub fn request(url: &str, accept: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    let resp = send(url, accept)?;
    match resp.status().as_u16() {
        200..=299 => Ok(resp),
        s => Err(status_error(s)),
    }
}

/// Lit une réponse JSON de l'API GitHub ; `None` si la ressource n'existe pas (404).
pub fn get_json(url: &str) -> Result<Option<Value>, String> {
    let mut resp = send(url, "application/vnd.github+json")?;
    match resp.status().as_u16() {
        200..=299 => {}
        404 => return Ok(None),
        s => return Err(status_error(s)),
    }
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| crate::tf!("Lecture de la réponse de GitHub : {e}", "Reading GitHub's response: {e}"))?;
    serde_json::from_str(&text).map(Some).map_err(|e| format!("JSON : {e}"))
}

fn latest_release(include_pre: bool) -> Result<Option<Release>, String> {
    let list = get_json(&format!("{API}/repos/{REPO}/releases?per_page=30"))?.ok_or_else(|| status_error(404))?;
    Ok(pick_release(&list, include_pre))
}

/// Télécharge l'installateur dans le dossier temporaire et vérifie son empreinte. Rend son chemin.
fn download_installer(release: &Release, progress: impl FnMut(u64)) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("CheckMate-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // le nom vient de GitHub : on n'en garde que des caractères sûrs
    let name: String = release
        .asset_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' })
        .collect();
    let path = dir.join(&name);
    let expected = Expected { sha256: release.sha256.clone(), size: release.size };
    download_to(&release.asset_url, "application/octet-stream", &path, &expected, progress)?;
    Ok(path)
}

/// Ce que l'on sait du fichier à télécharger, pour le vérifier.
pub struct Expected {
    /// empreinte SHA-256 en hexadécimal minuscule, si GitHub la donne
    pub sha256: Option<String>,
    /// taille annoncée (0 : inconnue), vérifiée seulement sans empreinte
    pub size: u64,
}

/// Télécharge `url` dans `path` (via `path.part`, renommé à la fin) et vérifie l'empreinte.
/// GitHub redirige vers son stockage de fichiers (`*.githubusercontent.com`).
pub fn download_to(
    url: &str,
    accept: &str,
    path: &Path,
    expected: &Expected,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".part");
    let partial = PathBuf::from(partial);
    let mut resp = request(url, accept)?;
    let mut reader = resp.body_mut().with_config().limit(2 << 30).reader();
    let mut f = std::fs::File::create(&partial).map_err(|e| e.to_string())?;
    let mut hash = <sha2::Sha256 as sha2::Digest>::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut received = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| crate::tf!("Téléchargement interrompu : {e}", "Download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        sha2::Digest::update(&mut hash, &buf[..n]);
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        received += n as u64;
        progress(received);
    }
    f.flush().map_err(|e| e.to_string())?;
    drop(f);

    let hex: String = sha2::Digest::finalize(hash).iter().map(|b| format!("{b:02x}")).collect();
    let matches = match &expected.sha256 {
        Some(h) => *h == hex,
        None => expected.size == 0 || expected.size == received,
    };
    if !matches {
        let _ = std::fs::remove_file(&partial);
        return Err(crate::i18n::tr("Fichier téléchargé corrompu (empreinte différente) : réessayez.").into());
    }
    let _ = std::fs::remove_file(path);
    std::fs::rename(&partial, path).map_err(|e| e.to_string())
}

// ====================================================================== installation

/// Dossier d'installation de l'exe en cours, si c'est une copie posée par l'installateur
/// (Uninstall.exe à côté) : c'est elle que l'installateur doit remplacer.
pub fn installed_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    dir.join("Uninstall.exe").is_file().then(|| dir.to_path_buf())
}

/// Lance l'installateur en silencieux ; l'appelant ferme ensuite CheckMate.
/// L'installateur attend la fermeture, remplace les fichiers puis relance CheckMate.
pub fn launch_installer(installer: &Path) -> Result<(), String> {
    let Some(dir) = installed_dir() else {
        return Err(crate::i18n::tr(
            "Cette copie de CheckMate n'a pas été posée par l'installateur : lancez l'installateur téléchargé vous-même.",
        )
        .into());
    };
    if !cfg!(windows) {
        return Err(crate::i18n::tr("Installation automatique : Windows seulement.").into());
    }
    // /D= doit être le dernier argument, sans guillemets (règle de NSIS)
    std::process::Command::new(installer)
        .arg("/S")
        .arg("/RELAUNCH")
        .arg(format!("/D={}", dir.display()))
        .spawn()
        .map(|_| ())
        .map_err(|e| crate::tf!("Lancement de l'installateur : {e}", "Starting the installer: {e}"))
}

// ====================================================================== ancien jeton

/// Efface le jeton GitHub rangé par les versions qui en demandaient un (dépôt encore privé) : il ne sert plus.
/// Windows : Gestionnaire d'identification (« CheckMate/github »). Ailleurs : fichier `github_token`.
pub fn forget_legacy_token() {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
        let target: Vec<u16> = "CheckMate/github".encode_utf16().chain(Some(0)).collect();
        // absent (cas normal) : erreur ignorée
        let _ = unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) };
    }
    let _ = std::fs::remove_file(crate::annotations::data_dir().join("github_token"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn version_ordering() {
        assert!(v("0.5.1") > v("0.5.0"));
        assert!(v("v0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("1.0.0-rc.1"));
        assert!(v("1.0.0-rc.1") > v("1.0.0-beta.11"));
        assert!(v("1.0.0-beta.11") > v("1.0.0-beta.2"));
        assert!(v("1.0.0-beta.2") > v("1.0.0-beta"));
        assert!(v("1.0.0-alpha.beta") > v("1.0.0-alpha.1"));
        assert_eq!(v("1.2.3+build.5"), v("1.2.3"));
        assert_eq!(v("v0.6.0-beta.1").to_string(), "0.6.0-beta.1");
        for bad in ["", "1.2", "1.2.3.4", "a.b.c", "1.2.3-", "1.2.3-a..b"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
        assert!(Version::parse(crate::app::VERSION).is_some());
    }

    fn release(tag: &str, pre: bool, draft: bool, asset: Option<&str>) -> Value {
        let assets: Vec<Value> = asset
            .map(|n| {
                serde_json::json!({
                    "name": n, "size": 42,
                    "browser_download_url": format!("https://github.com/x/y/releases/download/{tag}/{n}"),
                    "digest": "sha256:ABCDEF"
                })
            })
            .into_iter()
            .collect();
        serde_json::json!({ "tag_name": tag, "prerelease": pre, "draft": draft, "name": "", "body": "notes\r\nici",
            "html_url": "https://github.com/x", "assets": assets })
    }

    #[test]
    fn release_selection() {
        let list = Value::Array(vec![
            release("v0.5.0", false, false, Some("CheckMate_v0.5.0_Setup.exe")),
            release("v0.6.0-beta.1", true, false, Some("CheckMate_v0.6.0-beta.1_Setup.exe")),
            release("v0.5.2", false, false, Some("CheckMate_v0.5.2_Setup.exe")),
            release("v0.7.0", false, true, Some("CheckMate_v0.7.0_Setup.exe")), // brouillon
            release("v0.5.3", false, false, None),                              // sans installateur
            release("pas-une-version", false, false, Some("x_Setup.exe")),
        ]);
        let r = pick_release(&list, false).unwrap();
        assert_eq!(r.version, v("0.5.2"));
        assert_eq!(r.title, "CheckMate 0.5.2");
        assert_eq!(r.notes, "notes\nici");
        assert_eq!(r.sha256.as_deref(), Some("abcdef"));
        assert_eq!(r.size, 42);
        assert_eq!(r.asset_url, "https://github.com/x/y/releases/download/v0.5.2/CheckMate_v0.5.2_Setup.exe");
        let r = pick_release(&list, true).unwrap();
        assert_eq!(r.version, v("0.6.0-beta.1"));
        assert!(r.prerelease);
        assert!(pick_release(&Value::Array(vec![]), true).is_none());
        assert!(pick_release(&serde_json::json!({"message": "Not Found"}), true).is_none());
    }
}
