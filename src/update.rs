//! Mises à jour : recherche de la dernière Release GitHub (canal stable) ou du dernier build d'une branche
//! (canal « branche », Releases `dev-<branche>` publiées par l'Action « Dev build »), téléchargement de
//! l'installateur puis relance de CheckMate une fois installé.
//!
//! Identifiant de build : `X.Y.Z` pour une version stable, `X.Y.Z-g<commit>` pour un build de branche
//! (variables de compilation CHECKMATE_BUILD et CHECKMATE_CHANNEL posées par la CI).
//! L'installateur publié s'appelle `CheckMate_Setup_<identifiant>.exe`.
//!
//! Réglages : update/auto, update/channel ("" = stable, sinon nom de branche), update/token (dépôt privé),
//! update/skip (version ignorée), update/last_check.

use crate::app::{App, APP_NAME, VERSION};
use egui::{Color32, RichText};
use parking_lot::Mutex;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Dépôt GitHub des Releases (remplaçable par la variable d'environnement CHECKMATE_UPDATE_REPO).
const REPO: &str = "NpuiGit/CheckMate";
/// Vérification automatique au plus toutes les 4 heures (limite de l'API GitHub sans token : 60 requêtes/h par IP).
const AUTO_EVERY_SECS: i64 = 4 * 3600;

/// Commit du build de branche (ex. « g1a2b3c4 »), absent pour une version stable.
pub const BUILD: Option<&str> = option_env!("CHECKMATE_BUILD");
/// Branche dont vient ce build (canal par défaut d'un build de branche).
pub const BUILD_CHANNEL: Option<&str> = option_env!("CHECKMATE_CHANNEL");

/// Identifiant complet de ce build, comparé à celui de l'installateur publié.
pub fn build_id() -> String {
    match BUILD.filter(|b| !b.is_empty()) {
        Some(b) => format!("{VERSION}-{b}"),
        None => VERSION.to_string(),
    }
}

fn repo() -> String {
    std::env::var("CHECKMATE_UPDATE_REPO").ok().filter(|r| r.contains('/')).unwrap_or_else(|| REPO.to_string())
}

/// Nom de tag d'une branche : mêmes règles que `.github/workflows/dev-build.yml`.
pub fn branch_tag(branch: &str) -> String {
    let slug: String = branch.trim().chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '-' }).collect();
    format!("dev-{slug}")
}

#[derive(Clone, Debug)]
pub struct Release {
    /// identifiant de build de l'installateur (`0.4.11` ou `0.4.11-g1a2b3c4`)
    pub build: String,
    pub title: String,
    pub notes: String,
    pub page: String,
    pub asset_name: String,
    pub asset_api_url: String,
    pub asset_url: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release, u64, u64),
    Ready(Release, PathBuf),
    Error(String),
}

pub struct Updater {
    ctx: egui::Context,
    pub state: Arc<Mutex<State>>,
    /// branches publiées (Releases dev-*), chargées à la demande
    pub branches: Arc<Mutex<Option<Result<Vec<String>, String>>>>,
    /// recherche demandée par l'utilisateur : on affiche aussi « à jour » et les erreurs
    pub manual: bool,
    /// fenêtre « mise à jour » visible
    pub show: bool,
    /// fermer CheckMate (installateur lancé)
    pub quit: bool,
    /// fenêtre refermée par l'utilisateur depuis la dernière recherche
    dismissed: bool,
    /// texte saisi pour le canal « branche »
    pub branch_edit: String,
    pub token_edit: String,
    /// test du token : None = pas testé, Some(None) = en cours, Some(Some(r)) = résultat
    pub token_test: Arc<Mutex<Option<Option<Result<String, String>>>>>,
    /// ouvrir le guide du token (demandé depuis la fenêtre de mise à jour)
    pub open_guide: bool,
    last_auto: Option<std::time::Instant>,
}

#[derive(Clone)]
struct Query {
    channel: String,
    token: String,
}

impl Updater {
    pub fn new(ctx: egui::Context, settings: &crate::settings::Settings) -> Self {
        Updater {
            ctx,
            state: Arc::new(Mutex::new(State::Idle)),
            branches: Arc::new(Mutex::new(None)),
            manual: false,
            show: false,
            quit: false,
            dismissed: false,
            branch_edit: channel(settings),
            token_edit: settings.get_str("update/token", ""),
            token_test: Arc::new(Mutex::new(None)),
            open_guide: false,
            last_auto: None,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(*self.state.lock(), State::Checking | State::Downloading(..))
    }

    /// Recherche en arrière-plan. `manual` : demandée par l'utilisateur (sinon silencieuse).
    pub fn check(&mut self, settings: &mut crate::settings::Settings, manual: bool) {
        if self.busy() {
            return;
        }
        self.manual = manual;
        self.dismissed = false;
        if manual {
            self.show = true;
        }
        settings.set("update/last_check", chrono::Utc::now().timestamp());
        settings.save();
        let q = Query { channel: channel(settings), token: token(settings) };
        let skip = if manual { String::new() } else { settings.get_str("update/skip", "") };
        let state = self.state.clone();
        *state.lock() = State::Checking;
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let r = fetch_release(&q);
                let next = match r {
                    Ok(Some(rel)) if is_newer(&q.channel, &rel.build) && rel.build != skip => State::Available(rel),
                    Ok(Some(rel)) if rel.build == skip => State::UpToDate,
                    Ok(Some(_)) | Ok(None) => State::UpToDate,
                    Err(e) => State::Error(e),
                };
                log::info!("mise à jour ({}) : {:?}", if q.channel.is_empty() { "stable" } else { &q.channel }, match &next {
                    State::Available(r) => format!("disponible {}", r.build),
                    State::Error(e) => e.clone(),
                    _ => "à jour".into(),
                });
                *state.lock() = next;
                ctx.request_repaint();
            })
            .ok();
    }

    /// Vérification automatique : au démarrage puis toutes les 4 h, si l'option est cochée.
    pub fn auto_check(&mut self, settings: &mut crate::settings::Settings) {
        if !settings.get_bool("update/auto", true) || self.busy() {
            return;
        }
        if let Some(t) = self.last_auto {
            if t.elapsed().as_secs() < AUTO_EVERY_SECS as u64 {
                return;
            }
        }
        self.last_auto = Some(std::time::Instant::now());
        let last = settings.get_i64("update/last_check", 0);
        if chrono::Utc::now().timestamp() - last < AUTO_EVERY_SECS {
            return;
        }
        self.check(settings, false);
    }

    /// Liste des branches publiées (Releases `dev-*`).
    pub fn load_branches(&self, settings: &crate::settings::Settings) {
        let out = self.branches.clone();
        let tok = token(settings);
        let ctx = self.ctx.clone();
        *out.lock() = None;
        std::thread::spawn(move || {
            let r = list_branches(&tok);
            *out.lock() = Some(r);
            ctx.request_repaint();
        });
    }

    /// Vérifie que le token saisi donne accès au dépôt.
    pub fn test_token(&self) {
        let tok = self.token_edit.trim().to_string();
        let out = self.token_test.clone();
        let ctx = self.ctx.clone();
        *out.lock() = Some(None);
        std::thread::spawn(move || {
            let r = if tok.is_empty() {
                Err(crate::i18n::tr("Aucun token saisi.").to_string())
            } else {
                match api_get("", &tok) {
                    Ok(v) => Ok(crate::tf!(
                        "Token valide : accès à {}.",
                        "Valid token: access to {}.",
                        v.get("full_name").and_then(|x| x.as_str()).unwrap_or("?")
                    )),
                    Err(ApiError::NotFound) => Err(crate::tf!(
                        "Le token est accepté mais ne donne pas accès à {} : vérifiez « Repository access » et « Contents: Read-only ».",
                        "The token is accepted but has no access to {}: check \"Repository access\" and \"Contents: Read-only\".",
                        repo()
                    )),
                    Err(e) => Err(e.text("")),
                }
            };
            *out.lock() = Some(Some(r));
            ctx.request_repaint();
        });
    }

    fn download(&mut self, settings: &crate::settings::Settings, rel: Release) {
        let tok = token(settings);
        let state = self.state.clone();
        *state.lock() = State::Downloading(rel.clone(), 0, rel.size);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = download_asset(&rel, &tok, &state, &ctx);
            *state.lock() = match r {
                Ok(p) => State::Ready(rel, p),
                Err(e) => State::Error(e),
            };
            ctx.request_repaint();
        });
    }
}

pub fn channel(settings: &crate::settings::Settings) -> String {
    settings.get_str("update/channel", BUILD_CHANNEL.unwrap_or("")).trim().to_string()
}

fn token(settings: &crate::settings::Settings) -> String {
    let t = settings.get_str("update/token", "");
    if !t.trim().is_empty() {
        return t.trim().to_string();
    }
    std::env::var("CHECKMATE_GITHUB_TOKEN").unwrap_or_default().trim().to_string()
}

// ====================================================================== versions

/// « 0.4.11 », « v0.4.11 » ou « 0.4.11-g1a2b3c4 » → (0, 4, 11)
fn semver(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

/// L'installateur publié `remote` est-il à proposer, par rapport à ce build ?
fn is_newer(channel: &str, remote: &str) -> bool {
    is_newer_than(channel, remote, &build_id())
}

fn is_newer_than(channel: &str, remote: &str, current: &str) -> bool {
    if remote == current {
        return false;
    }
    if !channel.is_empty() {
        // build de branche : tout autre commit est proposé (y compris pour revenir en arrière)
        return true;
    }
    let (Some(r), Some(c)) = (semver(remote), semver(current)) else { return false };
    let current_is_dev = current.contains('-');
    // depuis un build de branche, on repasse sur la version stable si elle est au moins aussi récente
    r > c || (current_is_dev && r >= c)
}

// ====================================================================== GitHub

fn agent(download: bool) -> ureq::Agent {
    let b = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(if download { None } else { Some(Duration::from_secs(30)) })
        .timeout_per_read(Some(Duration::from_secs(60)))
        .user_agent(format!("{APP_NAME}-updater/{VERSION}"));
    // certificats du système : indispensable derrière un proxy d'entreprise qui inspecte le HTTPS
    #[cfg(windows)]
    let b = b.tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build());
    #[cfg(not(windows))]
    let b = b.tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build());
    b.build().into()
}

fn api_get(path: &str, tok: &str) -> Result<serde_json::Value, ApiError> {
    let url = if path.is_empty() { format!("https://api.github.com/repos/{}", repo()) } else { format!("https://api.github.com/repos/{}/{}", repo(), path) };
    let mut req = agent(false).get(&url).header("Accept", "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28");
    if !tok.is_empty() {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }
    match req.call() {
        Ok(mut r) => r.body_mut().with_config().limit(16 << 20).read_to_string().map_err(|e| ApiError::Other(e.to_string())).and_then(|t| serde_json::from_str(&t).map_err(|e| ApiError::Other(e.to_string()))),
        Err(ureq::Error::StatusCode(404)) => Err(ApiError::NotFound),
        Err(ureq::Error::StatusCode(c)) => Err(ApiError::Status(c, tok.is_empty())),
        Err(e) => Err(ApiError::Other(e.to_string())),
    }
}

enum ApiError {
    NotFound,
    Status(u16, bool),
    Other(String),
}

impl ApiError {
    fn text(self, what: &str) -> String {
        match self {
            ApiError::NotFound => what.to_string(),
            ApiError::Status(401, _) => crate::i18n::tr("Token GitHub refusé (401) : vérifiez-le dans Réglages > Général.").into(),
            ApiError::Status(403 | 429, true) => crate::i18n::tr("GitHub limite les requêtes sans token : réessayez plus tard ou renseignez un token GitHub.").into(),
            ApiError::Status(c, _) => crate::tf!("Réponse GitHub inattendue ({}).", "Unexpected GitHub response ({}).", c),
            ApiError::Other(e) => crate::tf!("GitHub injoignable : {}", "Cannot reach GitHub: {}", e),
        }
    }
}

fn not_found_text(q: &Query) -> String {
    if q.channel.is_empty() {
        if q.token.is_empty() {
            crate::i18n::tr("Aucune version publiée trouvée. Si le dépôt est privé, renseignez un token GitHub dans Réglages > Général.").into()
        } else {
            crate::i18n::tr("Aucune version publiée trouvée.").into()
        }
    } else {
        crate::tf!("Aucun build publié pour la branche « {} ».", "No build published for branch \"{}\".", q.channel)
    }
}

fn fetch_release(q: &Query) -> Result<Option<Release>, String> {
    let path = if q.channel.is_empty() { "releases/latest".to_string() } else { format!("releases/tags/{}", branch_tag(&q.channel)) };
    let v = api_get(&path, &q.token).map_err(|e| e.text(&not_found_text(q)))?;
    Ok(parse_release(&v))
}

fn installer_build(name: &str) -> Option<String> {
    let b = name.strip_prefix("CheckMate_Setup_")?.strip_suffix(".exe")?;
    Some(b.trim_start_matches('v').to_string())
}

fn parse_release(v: &serde_json::Value) -> Option<Release> {
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let asset = v.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(|n| n.as_str()).and_then(installer_build).is_some())?;
    let a = |k: &str| asset.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let name = a("name");
    // les notes de build de branche commencent par un commentaire HTML (pour la CI) : on le retire
    let notes = s("body").lines().filter(|l| !l.trim_start().starts_with("<!--")).collect::<Vec<_>>().join("\n").trim().to_string();
    Some(Release {
        build: installer_build(&name)?,
        title: if s("name").is_empty() { s("tag_name") } else { s("name") },
        notes,
        page: s("html_url"),
        asset_api_url: a("url"),
        asset_url: a("browser_download_url"),
        size: asset.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
        asset_name: name,
    })
}

fn list_branches(tok: &str) -> Result<Vec<String>, String> {
    let v = api_get("releases?per_page=100", tok).map_err(|e| e.text(crate::i18n::tr("Aucune version publiée trouvée.")))?;
    let mut out: Vec<String> = v
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|r| r.get("tag_name").and_then(|t| t.as_str()).is_some_and(|t| t.starts_with("dev-")))
                .filter_map(|r| {
                    // nom exact de la branche : <!-- checkmate-branch: feat/x --> en tête des notes
                    let body = r.get("body").and_then(|b| b.as_str()).unwrap_or("");
                    body.lines().find_map(|l| l.trim().strip_prefix("<!-- checkmate-branch:").and_then(|x| x.strip_suffix("-->")).map(|x| x.trim().to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out.dedup();
    Ok(out)
}

fn download_asset(rel: &Release, tok: &str, state: &Arc<Mutex<State>>, ctx: &egui::Context) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("CheckMate_update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&rel.asset_name);
    // avec un token : l'URL de l'API (seule possible pour un dépôt privé) ; la redirection vers le stockage
    // de GitHub ne reçoit pas le token (ureq ne le transmet pas à un autre hôte)
    let req = if !tok.is_empty() && !rel.asset_api_url.is_empty() {
        agent(true).get(&rel.asset_api_url).header("Accept", "application/octet-stream").header("Authorization", &format!("Bearer {tok}"))
    } else {
        agent(true).get(&rel.asset_url)
    };
    let resp = req.call().map_err(|e| crate::tf!("Téléchargement impossible : {}", "Download failed: {}", e))?;
    let total = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(rel.size);
    let mut rd = resp.into_body().into_reader();
    let part = dest.with_extension("part");
    let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 256 << 10];
    let mut done = 0u64;
    let mut last = std::time::Instant::now();
    loop {
        let n = rd.read(&mut buf).map_err(|e| crate::tf!("Téléchargement interrompu : {}", "Download interrupted: {}", e))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if last.elapsed().as_millis() > 100 {
            last = std::time::Instant::now();
            *state.lock() = State::Downloading(rel.clone(), done, total);
            ctx.request_repaint();
        }
    }
    drop(f);
    if total > 0 && done != total {
        return Err(crate::tf!("Téléchargement incomplet ({} / {} octets).", "Incomplete download ({} / {} bytes).", done, total));
    }
    std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// Lance l'installateur (mode mise à jour : seule la barre de progression s'affiche, puis CheckMate est relancé).
#[cfg(windows)]
fn run_installer(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    std::process::Command::new(path)
        .arg("/UPDATE")
        .arg(format!("/LANG={}", crate::i18n::lang()))
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map(|_| ())
        .map_err(|e| crate::tf!("Impossible de lancer l'installateur : {}", "Cannot start the installer: {}", e))
}

// ====================================================================== interface

fn grey(t: impl Into<String>) -> RichText {
    RichText::new(t.into()).color(Color32::from_gray(185))
}

fn mb(b: u64) -> String {
    format!("{:.1}", b as f64 / 1048576.0)
}

/// Fenêtre « Mise à jour » (affichée quand une mise à jour est trouvée ou que l'utilisateur a lancé la recherche).
pub fn show(app: &mut App, ctx: &egui::Context) {
    app.updater.auto_check(&mut app.settings);
    if app.updater.quit {
        app.updater.quit = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    }
    let st = app.updater.state.lock().clone();
    // recherche automatique : la fenêtre n'apparaît que si une mise à jour est disponible
    if !app.updater.show {
        if matches!(st, State::Available(_)) && !app.updater.dismissed {
            app.updater.show = true;
        } else {
            return;
        }
    }
    let mut open = true;
    let mut action: Option<u8> = None;
    let win = egui::Window::new(crate::ui::win_title(crate::i18n::tr("Mise à jour de CheckMate")))
        .id(egui::Id::new("update_window"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
    crate::ui::show_win(ctx, win, |ui| {
        ui.set_min_width(420.0);
        ui.set_max_width(560.0);
        let chan = channel(&app.settings);
        ui.label(grey(crate::tf!(
            "Version installée : {}   ·   Canal : {}",
            "Installed version: {}   ·   Channel: {}",
            build_id(),
            if chan.is_empty() { crate::i18n::tr("stable") } else { chan.as_str() }
        )));
        ui.add_space(6.0);
        match &st {
            State::Idle | State::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::i18n::tr("Recherche des mises à jour…"));
                });
            }
            State::UpToDate => {
                ui.label(crate::i18n::tr("CheckMate est à jour."));
            }
            State::Error(e) => {
                ui.label(RichText::new(e).color(crate::ui::ERR_C));
                ui.add_space(6.0);
                if ui.button(crate::i18n::tr("Configurer le token GitHub…")).clicked() {
                    action = Some(4);
                }
            }
            State::Available(r) => {
                ui.label(RichText::new(crate::tf!("Nouvelle version disponible : {}", "New version available: {}", r.build)).strong());
                notes(ui, r);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if cfg!(windows) {
                        if ui.button(RichText::new(crate::tf!("Installer ({} Mo)", "Install ({} MB)", mb(r.size))).strong()).clicked() {
                            action = Some(1);
                        }
                    } else if ui.button(crate::i18n::tr("Ouvrir la page de la version")).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(&r.page));
                    }
                    if ui.button(crate::i18n::tr("Plus tard")).clicked() {
                        action = Some(0);
                    }
                    if ui.button(crate::i18n::tr("Ignorer cette version")).clicked() {
                        action = Some(2);
                    }
                });
            }
            State::Downloading(r, done, total) => {
                ui.label(crate::tf!("Téléchargement de {}…", "Downloading {}…", r.asset_name));
                let frac = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(frac).text(format!("{} / {} Mo", mb(*done), mb(*total))).desired_width(400.0));
            }
            State::Ready(r, _) => {
                ui.label(crate::tf!(
                    "{} est téléchargée. CheckMate va se fermer pendant l'installation puis se relancer.",
                    "{} is downloaded. CheckMate will close during the installation and restart.",
                    r.build
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new(crate::i18n::tr("Installer et relancer")).strong()).clicked() {
                        action = Some(3);
                    }
                    if ui.button(crate::i18n::tr("Plus tard")).clicked() {
                        action = Some(0);
                    }
                });
            }
        }
    });
    if !open {
        action = Some(0);
    }
    match action {
        Some(0) => {
            app.updater.show = false;
            app.updater.manual = false;
            app.updater.dismissed = true;
        }
        Some(1) => {
            if let State::Available(r) = &st {
                app.updater.download(&app.settings, r.clone());
            }
        }
        Some(2) => {
            if let State::Available(r) = &st {
                app.settings.set("update/skip", r.build.as_str());
                app.settings.save();
            }
            app.updater.show = false;
            app.updater.manual = false;
            app.updater.dismissed = true;
        }
        Some(3) => {
            #[cfg(windows)]
            if let State::Ready(_, p) = &st {
                match run_installer(p) {
                    Ok(()) => app.updater.quit = true,
                    Err(e) => *app.updater.state.lock() = State::Error(e),
                }
            }
        }
        Some(4) => {
            app.updater.show = false;
            app.updater.manual = false;
            app.updater.dismissed = true;
            app.updater.open_guide = true;
            app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
        }
        _ => {}
    }
    if matches!(st, State::Checking | State::Downloading(..)) {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

fn notes(ui: &mut egui::Ui, r: &Release) {
    if !r.title.is_empty() {
        ui.label(grey(&r.title));
    }
    if !r.notes.is_empty() {
        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            ui.label(&r.notes);
        });
    }
    if !r.page.is_empty() {
        ui.hyperlink_to(crate::i18n::tr("Voir la version sur GitHub"), &r.page);
    }
}

/// Bloc « Mises à jour » de l'onglet Réglages > Général.
pub fn settings_section(app: &mut App, ui: &mut egui::Ui) {
    ui.vertical(|ui| {
        let mut auto = app.settings.get_bool("update/auto", true);
        if ui.checkbox(&mut auto, crate::i18n::tr("Rechercher automatiquement au démarrage")).changed() {
            app.settings.set("update/auto", auto);
            app.settings.save();
        }
        ui.add_space(4.0);
        let cur = channel(&app.settings);
        let mut new_chan: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Canal"));
            let mut stable = cur.is_empty();
            if ui.radio_value(&mut stable, true, crate::i18n::tr("Stable (dernière Release)")).clicked() && !cur.is_empty() {
                new_chan = Some(String::new());
            }
            if ui.radio_value(&mut stable, false, crate::i18n::tr("Build d'une branche")).clicked() && cur.is_empty() {
                let b = app.updater.branch_edit.trim().to_string();
                new_chan = Some(if b.is_empty() { "dev".into() } else { b });
            }
        });
        if !cur.is_empty() {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Branche"));
                let r = ui.add(egui::TextEdit::singleline(&mut app.updater.branch_edit).desired_width(220.0).hint_text("dev/ma-branche"));
                if r.lost_focus() && app.updater.branch_edit.trim() != cur && !app.updater.branch_edit.trim().is_empty() {
                    new_chan = Some(app.updater.branch_edit.trim().to_string());
                }
                let list = app.updater.branches.lock().clone();
                egui::ComboBox::from_id_salt("update_branches").selected_text(crate::i18n::tr("Branches publiées")).width(170.0).show_ui(ui, |ui| match &list {
                    None => {
                        ui.label(crate::i18n::tr("Cliquez sur ⟳ pour charger la liste."));
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(crate::ui::ERR_C));
                    }
                    Some(Ok(v)) if v.is_empty() => {
                        ui.label(crate::i18n::tr("Aucun build de branche publié."));
                    }
                    Some(Ok(v)) => {
                        for b in v {
                            if ui.selectable_label(*b == cur, b).clicked() {
                                new_chan = Some(b.clone());
                            }
                        }
                    }
                });
                if ui.button("⟳").on_hover_text(crate::i18n::tr("Charger la liste des branches publiées")).clicked() {
                    app.updater.load_branches(&app.settings);
                }
            });
        }
        if let Some(c) = new_chan {
            app.updater.branch_edit = if c.is_empty() { app.updater.branch_edit.clone() } else { c.clone() };
            app.settings.set("update/channel", c);
            app.settings.set("update/skip", "");
            app.settings.save();
        }
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Token GitHub"));
            let r = ui.add(egui::TextEdit::singleline(&mut app.updater.token_edit).password(true).desired_width(260.0).hint_text(crate::i18n::tr("requis : le dépôt est privé")));
            let test = ui.add_enabled(!matches!(*app.updater.token_test.lock(), Some(None)), egui::Button::new(crate::i18n::tr("Tester le token"))).clicked();
            if r.lost_focus() || test {
                app.settings.set("update/token", app.updater.token_edit.trim());
                app.settings.save();
            }
            if r.changed() {
                *app.updater.token_test.lock() = None;
            }
            if test {
                app.updater.test_token();
            }
        });
        match app.updater.token_test.lock().clone() {
            Some(None) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(grey(crate::i18n::tr("Test du token…")));
                });
            }
            Some(Some(Ok(t))) => {
                ui.label(RichText::new(t).color(crate::ui::OK_C));
            }
            Some(Some(Err(e))) => {
                ui.label(RichText::new(e).color(crate::ui::ERR_C));
            }
            None => {}
        }
        token_guide(app, ui);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let busy = app.updater.busy();
            if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Rechercher maintenant"))).clicked() {
                app.updater.check(&mut app.settings, true);
            }
            let st = app.updater.state.lock().clone();
            let txt = match st {
                State::Checking => crate::i18n::tr("Recherche…").to_string(),
                State::UpToDate => crate::i18n::tr("À jour.").to_string(),
                State::Available(r) => crate::tf!("Disponible : {}", "Available: {}", r.build),
                State::Downloading(_, d, t) => format!("{} / {} Mo", mb(d), mb(t)),
                State::Ready(r, _) => crate::tf!("{} prête à installer", "{} ready to install", r.build),
                State::Error(e) => e,
                State::Idle => String::new(),
            };
            ui.label(grey(txt));
        });
        ui.label(grey(crate::tf!(
            "Version installée : {}. Les builds de branche sont publiés par l'Action « Dev build » (Releases dev-<branche>).",
            "Installed version: {}. Branch builds are published by the \"Dev build\" Action (dev-<branch> Releases).",
            build_id()
        )));
    });
}

/// Page GitHub de création d'un token fine-grained, pré-remplie (nom, propriétaire, Contents: Read-only).
fn token_page() -> String {
    let owner = repo().split('/').next().unwrap_or("").to_string();
    format!(
        "https://github.com/settings/personal-access-tokens/new?name=CheckMate%20updates&description=Lecture%20des%20Releases%20CheckMate&target_name={owner}&contents=read"
    )
}

/// Guide « Comment obtenir un token ? », sous le champ du token (ouvert tant qu'aucun token n'est saisi).
fn token_guide(app: &mut App, ui: &mut egui::Ui) {
    let id = ui.make_persistent_id("token_guide");
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, app.updater.token_edit.trim().is_empty());
    if std::mem::take(&mut app.updater.open_guide) {
        state.set_open(true);
    }
    let repo = repo();
    let (owner, name) = repo.split_once('/').map(|(o, n)| (o.to_string(), n.to_string())).unwrap_or_default();
    state
        .show_header(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Comment obtenir un token GitHub ?")).strong());
        })
        .body(|ui| {
            ui.set_max_width(720.0);
            let en = crate::i18n::en();
            let h = |ui: &mut egui::Ui, t: &str| {
                ui.add_space(4.0);
                ui.label(RichText::new(t).strong());
            };
            ui.label(grey(if en {
                format!("The {repo} repository is private: GitHub only shows its releases to a token with read access. \
                 The token is only used to read releases and download the installer; it is stored on this computer \
                 (%APPDATA%\\CheckMate\\settings.json).")
            } else {
                format!("Le dépôt {repo} est privé : GitHub ne montre ses versions qu'à un token qui a le droit de le lire. \
                 Le token sert seulement à lire les versions et à télécharger l'installateur ; il est enregistré sur ce poste \
                 (%APPDATA%\\CheckMate\\settings.json).")
            }));

            h(ui, if en { "Team member" } else { "Utilisateur" });
            ui.label(if en {
                "1. Ask the repository owner for the CheckMate token (one token is shared by the whole team).\n\
                 2. Paste it into the \"GitHub token\" field above, then click \"Test token\".\n\
                 3. \"Check now\" should then say \"Up to date\" or offer a new version."
            } else {
                "1. Demandez le token CheckMate au responsable du dépôt (un seul token, le même pour toute l'équipe).\n\
                 2. Collez-le dans le champ « Token GitHub » ci-dessus, puis cliquez sur « Tester le token ».\n\
                 3. « Rechercher maintenant » doit ensuite afficher « À jour » ou proposer une nouvelle version."
            });

            h(ui, if en { "Repository owner (once)" } else { "Responsable du dépôt (une seule fois)" });
            ui.label(if en {
                format!("1. Signed in as {owner}, open the token page (button below): Settings > Developer settings > \
                 Personal access tokens > Fine-grained tokens > Generate new token.\n\
                 2. Token name: \"CheckMate updates\". Resource owner: {owner}. Expiration: your choice (renew it when it expires).\n\
                 3. Repository access: \"Only select repositories\" > {name}.\n\
                 4. Permissions > Repository permissions > Contents: \"Read-only\" (Metadata becomes read-only automatically). Nothing else.\n\
                 5. Generate token, copy it (it is shown only once) and send it to the team through a private channel.")
            } else {
                format!("1. Connecté au compte {owner}, ouvrez la page des tokens (bouton ci-dessous) : Settings > Developer settings > \
                 Personal access tokens > Fine-grained tokens > Generate new token.\n\
                 2. Token name : « CheckMate updates ». Resource owner : {owner}. Expiration : au choix (à renouveler à l'échéance).\n\
                 3. Repository access : « Only select repositories » > {name}.\n\
                 4. Permissions > Repository permissions > Contents : « Read-only » (Metadata passe seul en lecture). Rien d'autre.\n\
                 5. Generate token, copiez-le (il ne s'affiche qu'une fois) et transmettez-le à l'équipe par un canal privé.")
            });
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Ouvrir la page de création du token")).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(token_page()));
                }
                if ui.button(crate::i18n::tr("Copier le lien")).clicked() {
                    ui.ctx().copy_text(token_page());
                }
            });

            h(ui, if en { "Good to know" } else { "Bon à savoir" });
            ui.label(grey(if en {
                format!("• A fine-grained token can only read repositories of its owner: a collaborator cannot create one for {repo}, \
                 so the owner creates it and shares it. With \"Contents: Read-only\" on this single repository, it can read the code \
                 and the releases, nothing else.\n\
                 • Deployment on many computers: set the CHECKMATE_GITHUB_TOKEN environment variable instead of the field.\n\
                 • Expired or revoked token: the check says \"GitHub token rejected (401)\"; paste the new token here.")
            } else {
                format!("• Un token fine-grained ne lit que les dépôts de son propriétaire : un collaborateur ne peut pas en créer un pour {repo}, \
                 c'est donc le propriétaire qui le crée et le partage. Avec « Contents: Read-only » sur ce seul dépôt, il permet de lire \
                 le code et les versions, rien d'autre.\n\
                 • Déploiement sur plusieurs postes : variable d'environnement CHECKMATE_GITHUB_TOKEN à la place du champ.\n\
                 • Token expiré ou révoqué : la recherche affiche « Token GitHub refusé (401) » ; collez le nouveau token ici.")
            }));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(semver("v0.4.10"), Some((0, 4, 10)));
        assert_eq!(semver("0.5.0-g1a2b3c4"), Some((0, 5, 0)));
        assert!(is_newer_than("", "0.4.11", "0.4.10"));
        assert!(!is_newer_than("", "0.4.10", "0.4.10"));
        assert!(!is_newer_than("", "0.4.9", "0.4.10"));
        // build de branche → stable de même version
        assert!(is_newer_than("", "0.4.10", "0.4.10-gabc1234"));
        assert!(!is_newer_than("", "0.4.9", "0.4.10-gabc1234"));
        // canal branche : tout autre commit
        assert!(is_newer_than("dev", "0.4.10-gdef5678", "0.4.10-gabc1234"));
        assert!(!is_newer_than("dev", "0.4.10-gabc1234", "0.4.10-gabc1234"));
        assert!(is_newer_than("dev", "0.4.10-gabc1234", "0.4.10"));
    }

    #[test]
    fn tags_and_assets() {
        assert_eq!(branch_tag("feat/new UI"), "dev-feat-new-UI");
        assert_eq!(installer_build("CheckMate_Setup_0.4.11.exe").as_deref(), Some("0.4.11"));
        assert_eq!(installer_build("CheckMate_Setup_0.4.11-g1a2b3c4.exe").as_deref(), Some("0.4.11-g1a2b3c4"));
        assert_eq!(installer_build("CheckMate_v0.4.10.zip"), None);
    }

    /// Appel réel à GitHub : `CHECKMATE_GITHUB_TOKEN=… cargo test -- --ignored live`
    #[test]
    #[ignore]
    fn live() {
        let tok = std::env::var("CHECKMATE_GITHUB_TOKEN").unwrap_or_default();
        let v = match api_get("releases/latest", &tok) { Ok(v) => v, Err(ApiError::Other(e)) => panic!("{e}"), Err(ApiError::Status(c, _)) => panic!("status {c}"), Err(ApiError::NotFound) => panic!("404") };
        println!("latest: {:?} → {:?}", v.get("tag_name"), parse_release(&v).map(|r| r.build));
        println!("branches: {:?}", list_branches(&tok));
        println!("repo with token: {:?}", api_get("", &tok).ok().and_then(|v| v.get("full_name").cloned()));
    }
}
