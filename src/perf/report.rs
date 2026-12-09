//! Results (JSON) and comparison of two sets of runs (base / head).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Differences below this are ignored whatever their percentage (timer resolution, scheduler noise).
const FLOOR_MS: f64 = 0.02;

#[derive(Serialize, Deserialize, Clone)]
pub struct Sample {
    pub name: String,
    pub median_ms: f64,
    pub min_ms: f64,
    /// median absolute deviation, in % of the median: noise of this run
    pub mad_pct: f64,
    pub iters: usize,
    /// relative slowdown tolerated before reporting a regression
    pub tolerance: f64,
    /// derived values (images/s, MB/s…)
    #[serde(default)]
    pub extra: BTreeMap<String, f64>,
}

impl Sample {
    pub fn from_times(
        name: &str,
        tolerance: f64,
        times: &[f64],
        extra: impl Fn(f64) -> Vec<(&'static str, f64)>,
    ) -> Self {
        let med = median(times);
        let dev: Vec<f64> = times.iter().map(|t| (t - med).abs()).collect();
        let mad = median(&dev);
        Sample {
            name: name.into(),
            median_ms: med,
            min_ms: times.iter().copied().fold(f64::INFINITY, f64::min),
            mad_pct: if med > 0.0 { 100.0 * mad / med } else { 0.0 },
            iters: times.len(),
            tolerance,
            extra: extra(med).into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        }
    }
}

fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

#[derive(Serialize, Deserialize)]
pub struct Report {
    pub harness: u32,
    pub version: String,
    pub label: String,
    pub os: String,
    pub cpus: usize,
    pub quick: bool,
    pub results: Vec<Sample>,
}

impl Report {
    pub fn new(label: String, quick: bool, results: Vec<Sample>) -> Self {
        Report {
            harness: super::HARNESS_VERSION,
            version: crate::app::VERSION.to_string(),
            label,
            os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            cpus: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
            quick,
            results,
        }
    }
}

fn load(path: &str) -> Result<Report, String> {
    let s = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&s).map_err(|e| format!("{path}: {e}"))
}

/// Best (lowest) median of each scenario over several runs of the same build: interleaved runs on the same
/// machine, the slowest are those a neighbour disturbed.
fn best(reports: &[Report]) -> BTreeMap<String, Sample> {
    let mut out: BTreeMap<String, Sample> = BTreeMap::new();
    for r in reports {
        for s in &r.results {
            match out.get(&s.name) {
                Some(b) if b.median_ms <= s.median_ms => {}
                _ => {
                    out.insert(s.name.clone(), s.clone());
                }
            }
        }
    }
    out
}

#[derive(PartialEq, Clone, Copy)]
pub enum Verdict {
    Regression,
    Improvement,
    Same,
    New,
    Gone,
}

pub struct Row {
    pub name: String,
    pub base: Option<f64>,
    pub head: Option<f64>,
    pub change: f64,
    pub tolerance: f64,
    pub verdict: Verdict,
}

pub fn compare(base: &[Report], head: &[Report]) -> Vec<Row> {
    let (b, h) = (best(base), best(head));
    let mut names: Vec<&String> = b.keys().chain(h.keys()).collect();
    names.sort();
    names.dedup();
    let mut rows: Vec<Row> = names
        .into_iter()
        .map(|n| {
            let (bs, hs) = (b.get(n), h.get(n));
            let tolerance = hs.or(bs).map(|s| s.tolerance).unwrap_or(0.1);
            let (base, head) = (bs.map(|s| s.median_ms), hs.map(|s| s.median_ms));
            let (change, verdict) = match (base, head) {
                (Some(x), Some(y)) => {
                    let c = if x > 0.0 { (y - x) / x } else { 0.0 };
                    let v = if (y - x).abs() < FLOOR_MS || c.abs() <= tolerance {
                        Verdict::Same
                    } else if c > 0.0 {
                        Verdict::Regression
                    } else {
                        Verdict::Improvement
                    };
                    (c, v)
                }
                (None, _) => (0.0, Verdict::New),
                (_, None) => (0.0, Verdict::Gone),
            };
            Row { name: n.clone(), base, head, change, tolerance, verdict }
        })
        .collect();
    let rank = |v: Verdict| match v {
        Verdict::Regression => 0,
        Verdict::Improvement => 1,
        Verdict::New | Verdict::Gone => 2,
        Verdict::Same => 3,
    };
    rows.sort_by(|a, b| rank(a.verdict).cmp(&rank(b.verdict)).then(a.name.cmp(&b.name)));
    rows
}

pub fn markdown(rows: &[Row], base: &[Report], head: &[Report]) -> String {
    let fmt = |v: Option<f64>| v.map(|x| format!("{x:.3}")).unwrap_or_else(|| "—".into());
    let n_reg = rows.iter().filter(|r| r.verdict == Verdict::Regression).count();
    let n_imp = rows.iter().filter(|r| r.verdict == Verdict::Improvement).count();
    let mut s = String::from("## Performance\n\n");
    if n_reg > 0 {
        s += &format!("**{n_reg} regression(s)** beyond the noise margin");
    } else {
        s += "No regression beyond the noise margin";
    }
    if n_imp > 0 {
        s += &format!(", {n_imp} improvement(s)");
    }
    s += ".\n\n";
    if let (Some(b), Some(h)) = (base.first(), head.first()) {
        s += &format!(
            "Base: `{}` ({} run(s)) · head: `{}` ({} run(s)) · {} · {} CPUs{}\n\n",
            b.label,
            base.len(),
            h.label,
            head.len(),
            h.os,
            h.cpus,
            if h.quick { " · quick" } else { "" }
        );
        if b.harness != h.harness {
            s += "> The harness changed between base and head: compare with care.\n\n";
        }
    }
    s += "| Scenario | Base (ms) | Head (ms) | Change | Margin | |\n|---|---:|---:|---:|---:|---|\n";
    for r in rows {
        let mark = match r.verdict {
            Verdict::Regression => "🔴 slower",
            Verdict::Improvement => "🟢 faster",
            Verdict::Same => "",
            Verdict::New => "new",
            Verdict::Gone => "removed",
        };
        let change =
            if r.base.is_some() && r.head.is_some() { format!("{:+.1} %", r.change * 100.0) } else { String::new() };
        s += &format!(
            "| `{}` | {} | {} | {} | ±{:.0} % | {} |\n",
            r.name,
            fmt(r.base),
            fmt(r.head),
            change,
            r.tolerance * 100.0,
            mark
        );
    }
    s += "\nMedian time per run, best of the interleaved runs of each build. Wall-clock time on a shared CI \
          machine: a single red line near its margin may be noise; re-run the job to confirm.\n";
    s
}

/// Results of one build (no base): best median per scenario and derived values.
pub fn results_markdown(reports: &[Report]) -> String {
    let mut s = String::from("## Performance\n\n");
    if let Some(r) = reports.first() {
        s += &format!(
            "`{}` · CheckMate {} · {} run(s) · {} · {} CPUs{}\n\n",
            r.label,
            r.version,
            reports.len(),
            r.os,
            r.cpus,
            if r.quick { " · quick" } else { "" }
        );
    }
    s += "| Scenario | Median (ms) | Min (ms) | Noise | |\n|---|---:|---:|---:|---|\n";
    for (name, x) in best(reports) {
        let extra: Vec<String> = x.extra.iter().map(|(k, v)| format!("{v:.1} {}", k.replace('_', " "))).collect();
        s += &format!(
            "| `{name}` | {:.3} | {:.3} | ±{:.1} % | {} |\n",
            x.median_ms,
            x.min_ms,
            x.mad_pct,
            extra.join(", ")
        );
    }
    s
}

fn files_after(args: &[String], name: &str) -> Vec<String> {
    let Some(i) = args.iter().position(|a| a == name) else { return vec![] };
    args[i + 1..].iter().take_while(|a| !a.starts_with("--")).cloned().collect()
}

/// `compare [--base <a.json>…] --head <b.json>… [--md <out.md>] [--fail]`: exit code 3 on regression with `--fail`.
/// Without `--base`, prints the head results.
pub fn compare_cli(args: &[String]) -> i32 {
    let load_all = |files: Vec<String>| -> Result<Vec<Report>, String> { files.iter().map(|f| load(f)).collect() };
    let (base, head) = match (load_all(files_after(args, "--base")), load_all(files_after(args, "--head"))) {
        // no base: results table of the head alone
        (Ok(b), Ok(h)) if !h.is_empty() => (b, h),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("{e}");
            return 2;
        }
        _ => {
            eprintln!("usage: checkmate --perf compare --base <a.json>… --head <b.json>… [--md <out.md>] [--fail]");
            return 2;
        }
    };
    let rows = compare(&base, &head);
    let md = if base.is_empty() { results_markdown(&head) } else { markdown(&rows, &base, &head) };
    println!("{md}");
    if let Some(p) = super::opt(args, "--md") {
        if let Err(e) = std::fs::write(&p, &md) {
            eprintln!("cannot write {p}: {e}");
        }
    }
    let regressions = rows.iter().any(|r| r.verdict == Verdict::Regression);
    if regressions && super::flag(args, "--fail") {
        3
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(vals: &[(&str, f64)]) -> Report {
        let results = vals
            .iter()
            .map(|(n, v)| Sample {
                name: n.to_string(),
                median_ms: *v,
                min_ms: *v,
                mad_pct: 0.0,
                iters: 5,
                tolerance: 0.1,
                extra: BTreeMap::new(),
            })
            .collect();
        Report::new("t".into(), false, results)
    }

    #[test]
    fn median_and_noise() {
        let s = Sample::from_times("x", 0.1, &[3.0, 1.0, 2.0, 100.0], |m| vec![("double", m * 2.0)]);
        assert_eq!(s.median_ms, 2.5);
        assert_eq!(s.min_ms, 1.0);
        assert_eq!(s.extra["double"], 5.0);
        assert_eq!(s.mad_pct, 40.0); // deviations 0.5 1.5 0.5 97.5 → median 1.0
    }

    #[test]
    fn verdicts() {
        let base = [report(&[("a", 10.0), ("b", 10.0), ("c", 10.0), ("d", 0.010), ("gone", 1.0)])];
        // the best of two head runs counts: "a" is 10.5 (+5 %, within the 10 % margin)
        let head = [
            report(&[("a", 14.0), ("b", 12.0), ("c", 8.0), ("d", 0.025), ("new", 1.0)]),
            report(&[("a", 10.5), ("b", 13.0), ("c", 9.5), ("d", 0.020)]),
        ];
        let rows = compare(&base, &head);
        let v = |n: &str| rows.iter().find(|r| r.name == n).unwrap().verdict;
        assert!(v("a") == Verdict::Same);
        assert!(v("b") == Verdict::Regression);
        assert!(v("c") == Verdict::Improvement); // best head run 8.0: -20 %
        assert!(v("d") == Verdict::Same); // +100 % but 0.01 ms: below the floor
        assert!(v("new") == Verdict::New);
        assert!(v("gone") == Verdict::Gone);
        assert_eq!(rows[0].name, "b");
        let md = markdown(&rows, &base, &head);
        assert!(md.contains("1 regression(s)"));
        assert!(results_markdown(&head).contains("| `a` | 10.500 |"));
    }
}
