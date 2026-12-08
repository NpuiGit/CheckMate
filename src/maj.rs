//! Mises à jour depuis les Releases GitHub du dépôt.
//!
//! Le dépôt est privé : l'API demande un jeton personnel (fine-grained, lecture seule sur ce dépôt), saisi par
//! chaque utilisateur dans Réglages > Général et rangé dans le Gestionnaire d'identification de Windows. Le
//! jeton n'est jamais compilé dans l'exe. Sans jeton, la recherche marche quand même si le dépôt est public.
//!
//! Tout le réseau passe par des tâches de fond : l'interface lit l'état partagé (`Etat`) à chaque image.
//! L'installation lance l'installateur NSIS en silencieux (`/S /RELANCER /D=dossier`), puis ferme CheckMate :
//! l'installateur attend la fermeture, remplace les fichiers et relance l'application.

use parking_lot::Mutex;
use serde_json::Value;
use std::cmp::Ordering;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const DEPOT: &str = "NpuiGit/CheckMate";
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
    pub fn est_preversion(&self) -> bool {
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
    pub titre: String,
    pub notes: String,
    pub page: String,
    pub prerelease: bool,
    /// URL API de l'installateur (`/releases/assets/<id>`), lue avec `Accept: application/octet-stream`
    pub asset_url: String,
    pub asset_nom: String,
    pub taille: u64,
    /// empreinte SHA-256 donnée par GitHub (champ `digest` : « sha256:… »), en hexadécimal minuscule
    pub sha256: Option<String>,
}

/// Choisit, dans la liste rendue par `GET /repos/…/releases`, la release la plus récente qui a un
/// installateur `*_Setup.exe` ; les préversions seulement si `avec_pre`. Les brouillons sont ignorés.
pub fn choisir(liste: &Value, avec_pre: bool) -> Option<Release> {
    liste
        .as_array()?
        .iter()
        .filter_map(|r| {
            if r["draft"].as_bool().unwrap_or(false) {
                return None;
            }
            let prerelease = r["prerelease"].as_bool().unwrap_or(false);
            let version = Version::parse(r["tag_name"].as_str()?)?;
            if (prerelease || version.est_preversion()) && !avec_pre {
                return None;
            }
            let asset = r["assets"]
                .as_array()?
                .iter()
                .find(|a| a["name"].as_str().is_some_and(|n| n.to_ascii_lowercase().ends_with("_setup.exe")))?;
            Some(Release {
                titre: r["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| format!("CheckMate {version}")),
                version,
                notes: r["body"].as_str().unwrap_or("").replace("\r\n", "\n"),
                page: r["html_url"].as_str().unwrap_or("").to_string(),
                prerelease,
                asset_url: asset["url"].as_str()?.to_string(),
                asset_nom: asset["name"].as_str()?.to_string(),
                taille: asset["size"].as_u64().unwrap_or(0),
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
pub enum Etat {
    Inactif,
    Recherche,
    AJour,
    Disponible(Release),
    Telechargement { rel: Release, recu: u64 },
    Pret { rel: Release, chemin: PathBuf },
    Erreur(String),
}

pub struct Maj {
    etat: Arc<Mutex<Etat>>,
    /// fenêtre « Mise à jour » ouverte
    pub fenetre: bool,
}

impl Default for Maj {
    fn default() -> Self {
        Maj { etat: Arc::new(Mutex::new(Etat::Inactif)), fenetre: false }
    }
}

impl Maj {
    pub fn etat(&self) -> Etat {
        self.etat.lock().clone()
    }
    pub fn occupe(&self) -> bool {
        matches!(*self.etat.lock(), Etat::Recherche | Etat::Telechargement { .. })
    }
    /// Version proposée (bouton de la barre de menus), s'il y en a une.
    pub fn proposee(&self) -> Option<Version> {
        match &*self.etat.lock() {
            Etat::Disponible(r) | Etat::Telechargement { rel: r, .. } | Etat::Pret { rel: r, .. } => {
                Some(r.version.clone())
            }
            _ => None,
        }
    }

    /// Cherche une version plus récente que celle-ci, en tâche de fond.
    pub fn rechercher(&self, ctx: &egui::Context, avec_pre: bool) {
        if self.occupe() {
            return;
        }
        *self.etat.lock() = Etat::Recherche;
        let etat = self.etat.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("maj-recherche".into())
            .spawn(move || {
                let res = derniere_release(avec_pre);
                *etat.lock() = match res {
                    Ok(Some(r)) if r.version > version_actuelle() => Etat::Disponible(r),
                    Ok(_) => Etat::AJour,
                    Err(e) => Etat::Erreur(e),
                };
                ctx.request_repaint();
            })
            .ok();
    }

    /// Télécharge l'installateur de la release proposée, en tâche de fond.
    pub fn telecharger(&self, ctx: &egui::Context) {
        let rel = match &*self.etat.lock() {
            Etat::Disponible(r) => r.clone(),
            _ => return,
        };
        *self.etat.lock() = Etat::Telechargement { rel: rel.clone(), recu: 0 };
        let etat = self.etat.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("maj-telechargement".into())
            .spawn(move || {
                let res = telecharger_installateur(&rel, |recu| {
                    if let Etat::Telechargement { recu: r, .. } = &mut *etat.lock() {
                        *r = recu;
                    }
                    ctx.request_repaint();
                });
                *etat.lock() = match res {
                    Ok(chemin) => Etat::Pret { rel, chemin },
                    Err(e) => Etat::Erreur(e),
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

fn requete(url: &str, accept: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut req = agent().get(url).header("Accept", accept).header("X-GitHub-Api-Version", "2022-11-28");
    let jeton = jeton::lire();
    if let Some(j) = &jeton {
        req = req.header("Authorization", &format!("Bearer {j}"));
    }
    let rep = req.call().map_err(|e| crate::tf!("GitHub injoignable : {e}", "Cannot reach GitHub: {e}"))?;
    match rep.status().as_u16() {
        200..=299 => Ok(rep),
        401 => {
            Err(crate::i18n::tr("Jeton GitHub refusé (expiré ou révoqué) : changez-le dans Réglages > Général.").into())
        }
        // dépôt privé vu sans jeton, ou par un jeton qui n'a pas accès au dépôt
        403 | 404 if jeton.is_none() => {
            Err(crate::i18n::tr("Jeton GitHub nécessaire (dépôt privé) : ajoutez-le dans Réglages > Général.").into())
        }
        403 | 404 => Err(crate::i18n::tr(
            "Ce jeton GitHub n'a pas accès au dépôt CheckMate (droit « Contents : lecture » sur NpuiGit/CheckMate).",
        )
        .into()),
        s => Err(crate::tf!("Réponse inattendue de GitHub ({s})", "Unexpected response from GitHub ({s})")),
    }
}

fn derniere_release(avec_pre: bool) -> Result<Option<Release>, String> {
    let url = format!("{API}/repos/{DEPOT}/releases?per_page=30");
    let texte = requete(&url, "application/vnd.github+json")?
        .body_mut()
        .read_to_string()
        .map_err(|e| crate::tf!("Lecture de la réponse de GitHub : {e}", "Reading GitHub's response: {e}"))?;
    let liste: Value = serde_json::from_str(&texte).map_err(|e| format!("JSON : {e}"))?;
    Ok(choisir(&liste, avec_pre))
}

/// Télécharge l'installateur dans le dossier temporaire et vérifie son empreinte. Rend son chemin.
fn telecharger_installateur(rel: &Release, mut progres: impl FnMut(u64)) -> Result<PathBuf, String> {
    let dossier = std::env::temp_dir().join("CheckMate-maj");
    std::fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
    // le nom vient de GitHub : on n'en garde que des caractères sûrs
    let nom: String =
        rel.asset_nom.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    let chemin = dossier.join(&nom);
    let partiel = dossier.join(format!("{nom}.part"));

    // GitHub redirige vers un stockage signé ; ureq n'y renvoie pas l'en-tête Authorization
    let mut rep = requete(&rel.asset_url, "application/octet-stream")?;
    let mut lecteur = rep.body_mut().with_config().limit(2 << 30).reader();
    let mut f = std::fs::File::create(&partiel).map_err(|e| e.to_string())?;
    let mut hash = <sha2::Sha256 as sha2::Digest>::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut recu = 0u64;
    loop {
        let n = lecteur
            .read(&mut buf)
            .map_err(|e| crate::tf!("Téléchargement interrompu : {e}", "Download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        sha2::Digest::update(&mut hash, &buf[..n]);
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        recu += n as u64;
        progres(recu);
    }
    f.flush().map_err(|e| e.to_string())?;
    drop(f);

    let hex: String = sha2::Digest::finalize(hash).iter().map(|b| format!("{b:02x}")).collect();
    let attendu_ok = match &rel.sha256 {
        Some(h) => *h == hex,
        None => rel.taille == 0 || rel.taille == recu,
    };
    if !attendu_ok {
        let _ = std::fs::remove_file(&partiel);
        return Err(crate::i18n::tr("Installateur téléchargé corrompu (empreinte différente) : réessayez.").into());
    }
    let _ = std::fs::remove_file(&chemin);
    std::fs::rename(&partiel, &chemin).map_err(|e| e.to_string())?;
    Ok(chemin)
}

// ====================================================================== installation

/// Dossier d'installation de l'exe en cours, si c'est une copie posée par l'installateur
/// (Uninstall.exe à côté) : c'est elle que l'installateur doit remplacer.
pub fn dossier_installe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    dir.join("Uninstall.exe").is_file().then(|| dir.to_path_buf())
}

/// Lance l'installateur en silencieux ; l'appelant ferme ensuite CheckMate.
/// L'installateur attend la fermeture, remplace les fichiers puis relance CheckMate.
pub fn lancer_installateur(installateur: &Path) -> Result<(), String> {
    let Some(dir) = dossier_installe() else {
        return Err(crate::i18n::tr(
            "Cette copie de CheckMate n'a pas été posée par l'installateur : lancez l'installateur téléchargé vous-même.",
        )
        .into());
    };
    if !cfg!(windows) {
        return Err(crate::i18n::tr("Installation automatique : Windows seulement.").into());
    }
    // /D= doit être le dernier argument, sans guillemets (règle de NSIS)
    std::process::Command::new(installateur)
        .arg("/S")
        .arg("/RELANCER")
        .arg(format!("/D={}", dir.display()))
        .spawn()
        .map(|_| ())
        .map_err(|e| crate::tf!("Lancement de l'installateur : {e}", "Starting the installer: {e}"))
}

// ====================================================================== jeton

/// Jeton GitHub de l'utilisateur. Windows : Gestionnaire d'identification (« CheckMate/github »).
/// Ailleurs (développement) : fichier `github_token` dans le dossier de données, lisible par son seul propriétaire.
pub mod jeton {
    #[cfg(windows)]
    mod imp {
        use windows::core::{PCWSTR, PWSTR};
        use windows::Win32::Security::Credentials::{
            CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE,
            CRED_TYPE_GENERIC,
        };

        fn cible() -> Vec<u16> {
            "CheckMate/github".encode_utf16().chain(Some(0)).collect()
        }

        pub fn lire() -> Option<String> {
            let cible = cible();
            let mut p: *mut CREDENTIALW = std::ptr::null_mut();
            unsafe {
                CredReadW(PCWSTR(cible.as_ptr()), CRED_TYPE_GENERIC, None, &mut p).ok()?;
                let c = &*p;
                let octets = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
                CredFree(p as *const _);
                String::from_utf8(octets).ok()
            }
        }

        pub fn ecrire(j: &str) -> Result<(), String> {
            let mut cible = cible();
            let mut user: Vec<u16> = "CheckMate".encode_utf16().chain(Some(0)).collect();
            let mut blob = j.as_bytes().to_vec();
            let c = CREDENTIALW {
                Flags: CRED_FLAGS(0),
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(cible.as_mut_ptr()),
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                UserName: PWSTR(user.as_mut_ptr()),
                ..Default::default()
            };
            unsafe { CredWriteW(&c, 0) }.map_err(|e| e.to_string())
        }

        pub fn effacer() {
            let cible = cible();
            unsafe {
                let _ = CredDeleteW(PCWSTR(cible.as_ptr()), CRED_TYPE_GENERIC, None);
            }
        }
    }

    #[cfg(not(windows))]
    mod imp {
        fn fichier() -> std::path::PathBuf {
            crate::annotations::data_dir().join("github_token")
        }
        pub fn lire() -> Option<String> {
            std::fs::read_to_string(fichier()).ok()
        }
        pub fn ecrire(j: &str) -> Result<(), String> {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let f = fichier();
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
        pub fn effacer() {
            let _ = std::fs::remove_file(fichier());
        }
    }

    pub fn lire() -> Option<String> {
        imp::lire().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
    pub fn ecrire(j: &str) -> Result<(), String> {
        imp::ecrire(j.trim())
    }
    pub fn effacer() {
        imp::effacer()
    }
    /// Fin du jeton enregistré (« …ab12 »), pour montrer lequel est en place sans l'afficher.
    pub fn apercu() -> Option<String> {
        let j = lire()?;
        let fin: String = j.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        Some(format!("…{fin}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn ordre_des_versions() {
        assert!(v("0.5.1") > v("0.5.0"));
        assert!(v("v0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("1.0.0-rc.1"));
        assert!(v("1.0.0-rc.1") > v("1.0.0-beta.11"));
        assert!(v("1.0.0-beta.11") > v("1.0.0-beta.2"));
        assert!(v("1.0.0-beta.2") > v("1.0.0-beta"));
        assert!(v("1.0.0-alpha.beta") > v("1.0.0-alpha.1"));
        assert_eq!(v("1.2.3+build.5"), v("1.2.3"));
        assert_eq!(v("v0.6.0-beta.1").to_string(), "0.6.0-beta.1");
        for faux in ["", "1.2", "1.2.3.4", "a.b.c", "1.2.3-", "1.2.3-a..b"] {
            assert!(Version::parse(faux).is_none(), "{faux}");
        }
        assert!(Version::parse(crate::app::VERSION).is_some());
    }

    fn rel(tag: &str, pre: bool, draft: bool, asset: Option<&str>) -> Value {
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
    fn choix_de_la_release() {
        let liste = Value::Array(vec![
            rel("v0.5.0", false, false, Some("CheckMate_v0.5.0_Setup.exe")),
            rel("v0.6.0-beta.1", true, false, Some("CheckMate_v0.6.0-beta.1_Setup.exe")),
            rel("v0.5.2", false, false, Some("CheckMate_v0.5.2_Setup.exe")),
            rel("v0.7.0", false, true, Some("CheckMate_v0.7.0_Setup.exe")), // brouillon
            rel("v0.5.3", false, false, None),                              // sans installateur
            rel("pas-une-version", false, false, Some("x_Setup.exe")),
        ]);
        let r = choisir(&liste, false).unwrap();
        assert_eq!(r.version, v("0.5.2"));
        assert_eq!(r.titre, "CheckMate 0.5.2");
        assert_eq!(r.notes, "notes\nici");
        assert_eq!(r.sha256.as_deref(), Some("abcdef"));
        assert_eq!(r.taille, 42);
        let r = choisir(&liste, true).unwrap();
        assert_eq!(r.version, v("0.6.0-beta.1"));
        assert!(r.prerelease);
        assert!(choisir(&Value::Array(vec![]), true).is_none());
        assert!(choisir(&serde_json::json!({"message": "Not Found"}), true).is_none());
    }
}
