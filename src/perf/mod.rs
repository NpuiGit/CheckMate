//! Performance harness: `checkmate --perf …`.
//!
//! Headless benchmarks of the real code paths (startup, scanning, decoding, color, cache, interface frame), on
//! synthetic media generated on the fly (no project media needed), and comparison of two sets of runs to catch
//! regressions. See docs/performance.md.
//!
//! ```text
//! checkmate --perf run [--quick] [--filter <text>] [--out <file.json>] [--label <text>]
//! checkmate --perf compare --base <a.json>… --head <b.json>… [--md <file.md>] [--fail]
//! checkmate --perf list
//! ```
//!
//! Not measured (no window, no GPU here): texture upload, wgpu rendering, presentation, audio.

mod fixtures;
pub(crate) mod headless;
mod report;
mod scenarios;

use report::{Report, Sample};
use scenarios::Scenario;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Bumped when a scenario or its media changes so much that older results can't be compared.
pub const HARNESS_VERSION: u32 = 1;

/// Entry point: `args` are the arguments after `--perf`. Returns the process exit code.
pub fn main(args: Vec<String>) -> i32 {
    attach_console();
    let cmd = args.first().map(String::as_str).unwrap_or("run");
    let rest = args.get(1..).unwrap_or(&[]);
    match cmd {
        "run" => run(rest),
        "compare" => report::compare_cli(rest),
        "list" => {
            for s in scenarios::TABLE {
                println!("{:<20} ±{:>2.0} %  {}", s.name, s.tolerance * 100.0, s.about);
            }
            0
        }
        // internal: the process measured by the startup scenarios
        "child" => headless::child(rest),
        _ => {
            eprintln!("usage: checkmate --perf [run|compare|list] (see docs/performance.md)");
            2
        }
    }
}

/// Release exe on Windows has no console of its own (GUI subsystem): print to the terminal that started it.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // SAFETY: plain Win32 call without pointers; fails harmlessly if there is no parent console
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
#[cfg(not(windows))]
fn attach_console() {}

fn opt(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn run(args: &[String]) -> i32 {
    let quick = flag(args, "--quick");
    let filter = opt(args, "--filter");
    let out = opt(args, "--out").map(PathBuf::from);
    let label = opt(args, "--label").unwrap_or_default();
    let work = std::env::temp_dir().join(format!("checkmate-perf-{}", std::process::id()));
    // settings, annotations and session of the measured App stay in the work folder
    isolate_user_data(&work);
    let t0 = Instant::now();
    let mut runner = Runner { quick, filter, samples: vec![] };
    let fx = fixtures::Fixtures::new(work.join("media"));
    for (prefix, group) in scenarios::GROUPS {
        if scenarios::TABLE.iter().any(|s| s.name.starts_with(prefix) && runner.wants(s.name)) {
            group(&mut runner, &fx);
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    let report = Report::new(label, quick, runner.samples);
    eprintln!("{} measures in {:.0} s", report.results.len(), t0.elapsed().as_secs_f64());
    let json = serde_json::to_string_pretty(&report).unwrap_or_default();
    match out {
        Some(p) => {
            if let Err(e) = std::fs::write(&p, json) {
                eprintln!("cannot write {}: {e}", p.display());
                return 1;
            }
        }
        None => println!("{json}"),
    }
    0
}

/// Points the user data folder (`annotations::data_dir`) to `work/appdata` and writes neutral settings there:
/// no update check (no network), English, fixed cache budget.
fn isolate_user_data(work: &std::path::Path) {
    let appdata = work.join("appdata");
    let dir = appdata.join("CheckMate");
    let _ = std::fs::create_dir_all(&dir);
    let settings = serde_json::json!({
        "update/auto": false,
        "lang": "en",
        "cache_mb": 4096,
    });
    let _ = std::fs::write(dir.join("settings.json"), settings.to_string());
    // still single-threaded here: nothing reads the environment concurrently
    std::env::set_var("APPDATA", &appdata);
}

pub struct Runner {
    quick: bool,
    filter: Option<String>,
    samples: Vec<Sample>,
}

impl Runner {
    pub fn wants(&self, name: &str) -> bool {
        self.filter.as_ref().is_none_or(|f| name.contains(f.as_str()))
    }

    /// Measures `iter` (which returns the time of its measured part only) until the time budget is spent, after a
    /// warm-up run. `extra` derives values (throughput…) from the median.
    pub fn measure(
        &mut self,
        s: &Scenario,
        budget: Duration,
        mut iter: impl FnMut() -> Duration,
        extra: impl Fn(f64) -> Vec<(&'static str, f64)>,
    ) {
        if !self.wants(s.name) {
            return;
        }
        let (budget, min_iters, max_iters) =
            if self.quick { (budget / 3, 3usize, 50usize) } else { (budget, 5usize, 200usize) };
        let _ = iter(); // warm-up: lazy statics, allocator, page cache
        let start = Instant::now();
        let mut times = vec![];
        while times.len() < min_iters || (start.elapsed() < budget && times.len() < max_iters) {
            times.push(iter().as_secs_f64() * 1000.0);
        }
        let sample = Sample::from_times(s.name, s.tolerance, &times, extra);
        eprintln!(
            "{:<20} {:>9.3} ms  (min {:.3}, ±{:.1} %, {} runs)",
            sample.name, sample.median_ms, sample.min_ms, sample.mad_pct, sample.iters
        );
        self.samples.push(sample);
    }
}

/// Times `f`.
pub fn timed(f: impl FnOnce()) -> Duration {
    let t = Instant::now();
    f();
    t.elapsed()
}
