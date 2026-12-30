//! One CheckMate window per installed exe: a launch with paths (Explorer's "Open with CheckMate", a double-click
//! on a .mov, a script) while CheckMate already runs hands them to the open window and exits.
//!
//! The first instance holds an exclusive lock on `instance-<exe>.lock` (in the user folder) for its whole life and
//! listens on a loopback TCP port, written with a random token to `instance-<exe>.json`. A later launch that can't
//! take the lock reads that file and sends its paths (one JSON line, with the token); the window opens them.
//! Explorer starts one process per selected file: the window gathers the paths that arrive close together into one
//! opening (two files → A and B, see `app/launch.rs`).
//!
//! The lock and file names carry a hash of the exe path: another install or a dev build has its own window.
//! Any failure (no user folder, no socket, no answer) falls back on opening a window as before.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::{Duration, Instant};

/// Where the paths go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    /// one media → A, two → A and B (like a drop on the window)
    #[default]
    Auto,
    /// "Open as A": replaces A, keeps B
    A,
    /// "Open as B": compared with A
    B,
}

/// Paths of one launch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub slot: Slot,
    pub paths: Vec<PathBuf>,
}

/// What the running instance wrote for the next launches.
#[derive(Serialize, Deserialize)]
struct Info {
    port: u16,
    token: String,
    pid: u32,
}

/// One line sent by a later launch.
#[derive(Serialize, Deserialize)]
struct Msg {
    token: String,
    req: Request,
}

/// How long a later launch tries to reach the running instance (which may still be starting) before opening its
/// own window.
const FORWARD_WAIT: Duration = Duration::from_secs(5);

pub enum Start {
    /// This process opens the window; `Some` = it is the first instance and receives the next launches.
    Primary(Option<Server>),
    /// Paths handed to the running instance: this process exits.
    Forwarded,
}

/// The running instance's side: launches received while the window is open.
pub struct Server {
    /// kept open (and locked) as long as the process lives; the system frees the lock when it ends, even on a crash
    _lock: std::fs::File,
    rx: mpsc::Receiver<Request>,
    ctx: Arc<OnceLock<egui::Context>>,
}

impl Server {
    /// The window to wake up when a launch arrives (paths received before are kept until polled).
    pub fn set_ctx(&self, ctx: &egui::Context) {
        let _ = self.ctx.set(ctx.clone());
    }

    /// Next launch received, if any (never blocks).
    pub fn try_recv(&self) -> Option<Request> {
        self.rx.try_recv().ok()
    }
}

/// Called before the window opens: either this process becomes the instance, or it hands `req` to the running one.
/// A launch without paths always opens its own window (a second window on purpose).
pub fn start(req: &Request) -> Start {
    let Ok(exe) = std::env::current_exe() else {
        return Start::Primary(None);
    };
    start_in(&crate::annotations::data_dir(), &exe_key(&exe), req, FORWARD_WAIT)
}

fn start_in(dir: &Path, key: &str, req: &Request, wait: Duration) -> Start {
    let _ = std::fs::create_dir_all(dir);
    let info = dir.join(format!("instance-{key}.json"));
    let lock = match std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(format!("instance-{key}.lock")))
    {
        Ok(f) => f,
        Err(e) => {
            log::warn!("instance: lock file: {e}");
            return Start::Primary(None);
        }
    };
    match lock.try_lock() {
        Ok(()) => match serve(lock, &info) {
            Ok(s) => Start::Primary(Some(s)),
            Err(e) => {
                log::warn!("instance: cannot listen: {e}");
                Start::Primary(None)
            }
        },
        Err(std::fs::TryLockError::WouldBlock) if !req.paths.is_empty() => match forward(&info, req, wait) {
            Ok(()) => {
                log::info!("instance: {:?} handed to the open window", req.paths);
                Start::Forwarded
            }
            Err(e) => {
                log::warn!("instance: open window unreachable ({e}), opening another one");
                Start::Primary(None)
            }
        },
        Err(std::fs::TryLockError::WouldBlock) => Start::Primary(None),
        Err(std::fs::TryLockError::Error(e)) => {
            log::warn!("instance: lock: {e}");
            Start::Primary(None)
        }
    }
}

/// Stable short name of an exe path (case ignored, as on Windows): FNV-1a, hex.
fn exe_key(exe: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in exe.to_string_lossy().to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// 128 random bits as hex (std's randomly keyed hasher: no extra dependency).
fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    (0..2u32)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(nanos);
            h.write_u32(std::process::id());
            h.write_u32(i);
            format!("{:016x}", h.finish())
        })
        .collect()
}

fn serve(lock: std::fs::File, info: &Path) -> std::io::Result<Server> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let token = new_token();
    let data = serde_json::to_string(&Info { port, token: token.clone(), pid: std::process::id() })?;
    // written whole then renamed: a launch never reads half a file
    let tmp = info.with_extension("json.tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, info)?;
    let (tx, rx) = mpsc::channel();
    let ctx: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());
    let wake = ctx.clone();
    std::thread::Builder::new().name("instance".into()).spawn(move || {
        for stream in listener.incoming() {
            let Some(req) = stream.ok().and_then(|s| read_request(s, &token)) else {
                continue;
            };
            if tx.send(req).is_err() {
                break;
            }
            if let Some(c) = wake.get() {
                c.request_repaint();
            }
        }
    })?;
    Ok(Server { _lock: lock, rx, ctx })
}

/// One line from a later launch: answered `ok` if its token is the right one.
fn read_request(s: TcpStream, token: &str) -> Option<Request> {
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut line = String::new();
    BufReader::new((&s).take(1 << 20)).read_line(&mut line).ok()?;
    let m: Msg = serde_json::from_str(line.trim()).ok()?;
    if m.token != token {
        log::warn!("instance: launch refused (wrong token)");
        return None;
    }
    (&s).write_all(b"ok\n").ok()?;
    Some(m.req)
}

/// Sends `req` to the running instance, retrying while it starts (its file may not be written yet).
fn forward(info: &Path, req: &Request, wait: Duration) -> Result<(), String> {
    let t0 = Instant::now();
    loop {
        match try_forward(info, req) {
            Ok(()) => return Ok(()),
            Err(e) if t0.elapsed() >= wait => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn try_forward(info: &Path, req: &Request) -> Result<(), String> {
    let text = std::fs::read_to_string(info).map_err(|e| e.to_string())?;
    let i: Info = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    // this process was started by the user (Explorer): it may give the foreground to the open window
    allow_foreground(i.pid);
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, i.port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(1)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(3))).map_err(|e| e.to_string())?;
    let line = serde_json::to_string(&Msg { token: i.token, req: req.clone() }).map_err(|e| e.to_string())?;
    s.write_all(format!("{line}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(&s).read_line(&mut reply).map_err(|e| e.to_string())?;
    if reply.trim() == "ok" {
        Ok(())
    } else {
        Err("no answer".into())
    }
}

#[cfg(windows)]
fn allow_foreground(pid: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    // SAFETY: takes a process number only; refused harmlessly if it is wrong
    unsafe {
        AllowSetForegroundWindow(pid);
    }
}
#[cfg(not(windows))]
fn allow_foreground(_pid: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cm_instance_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn second_launch_is_handed_to_the_first() {
        let dir = temp_dir("forward");
        let first = Request { slot: Slot::Auto, paths: vec![PathBuf::from("/shots/a.mov")] };
        let Start::Primary(Some(server)) = start_in(&dir, "k", &first, Duration::from_secs(2)) else {
            panic!("first launch should own the instance");
        };
        let second = Request { slot: Slot::B, paths: vec![PathBuf::from("/shots/b.mov")] };
        assert!(matches!(start_in(&dir, "k", &second, Duration::from_secs(2)), Start::Forwarded));
        let t0 = Instant::now();
        let got = loop {
            if let Some(r) = server.try_recv() {
                break r;
            }
            assert!(t0.elapsed() < Duration::from_secs(2), "nothing received");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(got, second);
        // a launch without paths opens its own window
        let empty = Request::default();
        assert!(matches!(start_in(&dir, "k", &empty, Duration::from_secs(2)), Start::Primary(None)));
        // another exe: its own instance
        assert!(matches!(start_in(&dir, "other", &second, Duration::from_secs(2)), Start::Primary(Some(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_token_is_refused() {
        let dir = temp_dir("token");
        let Start::Primary(Some(server)) = start_in(&dir, "k", &Request::default(), Duration::from_secs(1)) else {
            panic!("first launch should own the instance");
        };
        let info = dir.join("instance-k.json");
        let mut i: Info = serde_json::from_str(&std::fs::read_to_string(&info).unwrap()).unwrap();
        i.token = "0".repeat(32);
        std::fs::write(&info, serde_json::to_string(&i).unwrap()).unwrap();
        let req = Request { slot: Slot::Auto, paths: vec![PathBuf::from("/x.exr")] };
        assert!(try_forward(&info, &req).is_err());
        assert!(server.try_recv().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exe_key_ignores_case() {
        assert_eq!(exe_key(Path::new(r"C:\Apps\CheckMate.exe")), exe_key(Path::new(r"c:\apps\checkmate.EXE")));
        assert_ne!(exe_key(Path::new(r"C:\Apps\CheckMate.exe")), exe_key(Path::new(r"C:\Dev\CheckMate.exe")));
    }
}
