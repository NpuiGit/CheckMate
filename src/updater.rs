//! Mises à jour depuis les Releases GitHub du dépôt.
//!
//! Le dépôt est privé : l'API demande un jeton personnel (fine-grained, lecture seule sur ce dépôt), saisi par
//! chaque utilisateur dans Réglages > Général et rangé dans le Gestionnaire d'identification de Windows. Le
//! jeton n'est jamais compilé dans l'exe. Sans jeton, la recherche marche quand même si le dépôt est public.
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
    /// URL API de l'installateur (`/releases/assets/<id>`), lue avec `Accept: application/octet-stream`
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
                asset_url: asset["url"].as_str()?.to_string(),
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

pub fn request(url: &str, accept: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut req = agent().get(url).header("Accept", accept).header("X-GitHub-Api-Version", "2022-11-28");
    let token = token::read();
    if let Some(j) = &token {
        req = req.header("Authorization", &format!("Bearer {j}"));
    }
    let resp = req.call().map_err(|e| crate::tf!("GitHub injoignable : {e}", "Cannot reach GitHub: {e}"))?;
    match resp.status().as_u16() {
        200..=299 => Ok(resp),
        401 => {
            Err(crate::i18n::tr("Jeton GitHub refusé (expiré ou révoqué) : changez-le dans Réglages > Général.").into())
        }
        // dépôt privé vu sans jeton, ou par un jeton qui n'a pas accès au dépôt
        403 | 404 if token.is_none() => {
            Err(crate::i18n::tr("Jeton GitHub nécessaire (dépôt privé) : ajoutez-le dans Réglages > Général.").into())
        }
        403 | 404 => Err(crate::i18n::tr(
            "Ce jeton GitHub n'a pas accès au dépôt CheckMate (droits « Contents » et « Actions » en lecture sur NpuiGit/CheckMate).",
        )
        .into()),
        s => Err(crate::tf!("Réponse inattendue de GitHub ({s})", "Unexpected response from GitHub ({s})")),
    }
}

fn latest_release(include_pre: bool) -> Result<Option<Release>, String> {
    let url = format!("{API}/repos/{REPO}/releases?per_page=30");
    let text = request(&url, "application/vnd.github+json")?
        .body_mut()
        .read_to_string()
        .map_err(|e| crate::tf!("Lecture de la réponse de GitHub : {e}", "Reading GitHub's response: {e}"))?;
    let list: Value = serde_json::from_str(&text).map_err(|e| format!("JSON : {e}"))?;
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
/// GitHub redirige vers un stockage signé ; ureq n'y renvoie pas l'en-tête Authorization.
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

// ====================================================================== jeton

/// Jeton GitHub de l'utilisateur. Windows : Gestionnaire d'identification (« CheckMate/github »).
/// Ailleurs (développement) : fichier `github_token` dans le dossier de données, lisible par son seul propriétaire.
pub mod token {
    #[cfg(windows)]
    mod imp {
        use windows::core::{PCWSTR, PWSTR};
        use windows::Win32::Security::Credentials::{
            CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE,
            CRED_TYPE_GENERIC,
        };

        fn target() -> Vec<u16> {
            "CheckMate/github".encode_utf16().chain(Some(0)).collect()
        }

        pub fn read() -> Option<String> {
            let target = target();
            let mut p: *mut CREDENTIALW = std::ptr::null_mut();
            unsafe {
                CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut p).ok()?;
                let c = &*p;
                let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
                CredFree(p as *const _);
                String::from_utf8(bytes).ok()
            }
        }

        pub fn write(j: &str) -> Result<(), String> {
            let mut target = target();
            let mut user: Vec<u16> = "CheckMate".encode_utf16().chain(Some(0)).collect();
            let mut blob = j.as_bytes().to_vec();
            let c = CREDENTIALW {
                Flags: CRED_FLAGS(0),
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target.as_mut_ptr()),
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                UserName: PWSTR(user.as_mut_ptr()),
                ..Default::default()
            };
            unsafe { CredWriteW(&c, 0) }.map_err(|e| e.to_string())
        }

        pub fn delete() {
            let target = target();
            unsafe {
                let _ = CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None);
            }
        }
    }

    #[cfg(not(windows))]
    mod imp {
        fn file() -> std::path::PathBuf {
            crate::annotations::data_dir().join("github_token")
        }
        pub fn read() -> Option<String> {
            std::fs::read_to_string(file()).ok()
        }
        pub fn write(j: &str) -> Result<(), String> {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let f = file();
            if let Some(d) = f.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            let mut o = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&f)
                .map_err(|e| e.to_string())?;
            o.write_all(j.as_bytes()).map_err(|e| e.to_string())
        }
        pub fn delete() {
            let _ = std::fs::remove_file(file());
        }
    }

    pub fn read() -> Option<String> {
        imp::read().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
    pub fn write(j: &str) -> Result<(), String> {
        imp::write(j.trim())
    }
    pub fn delete() {
        imp::delete()
    }
    /// Fin du jeton enregistré (« …ab12 »), pour montrer lequel est en place sans l'afficher.
    pub fn preview() -> Option<String> {
        let j = read()?;
        let tail: String = j.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        Some(format!("…{tail}"))
    }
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
                    "url": format!("https://api.github.com/repos/x/y/releases/assets/{tag}"),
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
        let r = pick_release(&list, true).unwrap();
        assert_eq!(r.version, v("0.6.0-beta.1"));
        assert!(r.prerelease);
        assert!(pick_release(&Value::Array(vec![]), true).is_none());
        assert!(pick_release(&serde_json::json!({"message": "Not Found"}), true).is_none());
    }
}
