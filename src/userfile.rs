//! JSON files of the user folder (settings, projects, notes), written by every open CheckMate window: a second
//! window opened on purpose, or a dev build next to the installed version.
//!
//! Each window keeps its own copy in memory. Saving reads the file again and only writes this window's own changes
//! over it (`merge`), so what another window saved meanwhile stays. A file that can't be parsed is never written
//! over: it is set aside first (`set_aside`).

use serde_json::{Map, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A file as it is on the disk now.
pub enum Disk {
    Missing,
    Text(String),
    /// there, but can't be read right now (locked, access refused…): never write over it
    Unreadable(io::Error),
}

pub fn read(path: &Path) -> Disk {
    match std::fs::read(path) {
        // not UTF-8: damaged, kept as text so that it doesn't parse and gets set aside
        Ok(b) => Disk::Text(String::from_utf8_lossy(&b).into_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Disk::Missing,
        Err(e) => Disk::Unreadable(e),
    }
}

/// Writes a file through a temporary one and a rename: never half-written. The temporary has the process id in its
/// name, so that two windows never write the same one.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension(format!("{}.json.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Held between reading a file and writing it back, so that two windows don't do it at the same time. Never waits
/// long: a window stuck while holding it must not freeze this one.
pub fn lock(path: &Path) -> Option<std::fs::File> {
    const WAIT: Duration = Duration::from_millis(200);
    let dir = path.parent()?;
    let _ = std::fs::create_dir_all(dir);
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("write.lock")).ok()?;
    let start = Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Some(f),
            Err(std::fs::TryLockError::WouldBlock) if start.elapsed() < WAIT => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    }
}

/// Renames a file that can't be parsed (`name.unreadable-<date>.json.bak`) and returns its new path.
pub fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let aside = path.with_extension(format!("unreadable-{stamp}.json.bak"));
    std::fs::rename(path, &aside)?;
    log::warn!("{} unreadable, kept as {}", path.display(), aside.display());
    Ok(aside)
}

/// Lists whose items are merged one by one; any other list changed on both sides is taken whole.
const LISTS: [&str; 10] = [
    "validated_versions",
    "bookmarks",
    "media",
    "expanded",
    "collapsed_depts",
    "collapsed_groups",
    "depts",
    "known",
    "shapes",
    "images",
];

/// What to write: `theirs` (the file now) with the changes made here since `base` (the file as this window last
/// knew it) to `mine`. Changed on both sides: this window's value, the latest.
pub fn merge(base: &Value, mine: &Value, theirs: &Value) -> Value {
    merge_opt("", Some(base), Some(mine), Some(theirs)).unwrap_or_else(|| mine.clone())
}

fn merge_opt(key: &str, base: Option<&Value>, mine: Option<&Value>, theirs: Option<&Value>) -> Option<Value> {
    if mine == base {
        return theirs.cloned();
    }
    if theirs == base || theirs == mine {
        return mine.cloned();
    }
    match (mine, theirs) {
        (Some(Value::Object(m)), Some(Value::Object(t))) => {
            let b = base.and_then(Value::as_object);
            let mut out = Map::new();
            for k in t.keys().chain(m.keys().filter(|k| !t.contains_key(*k))) {
                if let Some(v) = merge_opt(k, b.and_then(|b| b.get(k)), m.get(k), t.get(k)) {
                    out.insert(k.clone(), v);
                }
            }
            Some(Value::Object(out))
        }
        (Some(Value::Array(m)), Some(Value::Array(t))) => {
            let b = base.and_then(Value::as_array).map_or(&[][..], |b| b);
            if LISTS.contains(&key) {
                let mut out: Vec<Value> = t.iter().filter(|x| m.contains(x) || !b.contains(x)).cloned().collect();
                out.extend(m.iter().filter(|x| !b.contains(x) && !t.contains(x)).cloned());
                Some(Value::Array(out))
            } else if m.iter().chain(t).all(|x| id(x).is_some()) {
                let find = |l: &'_ [Value], x: &Value| l.iter().position(|y| id(y) == id(x));
                let at = |l: &'_ [Value], x: &Value| find(l, x).map(|i| l[i].clone());
                let mut out: Vec<Value> = vec![];
                for x in t.iter().chain(m.iter().filter(|x| find(t, x).is_none())) {
                    out.extend(merge_opt(key, at(b, x).as_ref(), at(m, x).as_ref(), at(t, x).as_ref()));
                }
                Some(Value::Array(out))
            } else {
                mine.cloned()
            }
        }
        // deleted here, changed by another window: a note is kept, a project (deleted on purpose, after a question) is not
        (None, t) => t.filter(|_| key != "projects").cloned(),
        _ => mine.cloned(),
    }
}

/// Identifier of a project or of a note.
fn id(v: &Value) -> Option<&str> {
    v.get("id")?.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_the_changes_of_both_sides() {
        let base = json!({"a": 1, "b": 1, "gone": 1, "validated_versions": ["x", "y"]});
        let mine = json!({"a": 2, "b": 1, "gone": 1, "validated_versions": ["y", "z"]});
        let theirs = json!({"a": 1, "b": 3, "new": 5, "validated_versions": ["x", "y", "w"]});
        assert_eq!(
            merge(&base, &mine, &theirs),
            json!({"a": 2, "b": 3, "new": 5, "validated_versions": ["y", "w", "z"]})
        );
        // same value changed on both sides: this window's
        assert_eq!(merge(&json!({"a": 1}), &json!({"a": 2}), &json!({"a": 3})), json!({"a": 2}));
    }

    #[test]
    fn items_with_an_id_are_merged_one_by_one() {
        let base = json!({"notes": [{"id": "1", "t": "a"}, {"id": "2", "t": "b"}, {"id": "3", "t": "c"}]});
        // here: 1 changed, 2 and 3 deleted, 4 added
        let mine = json!({"notes": [{"id": "1", "t": "A"}, {"id": "4", "t": "d"}]});
        // there: 2 untouched, 3 changed, 5 added
        let theirs = json!({"notes": [{"id": "1", "t": "a"}, {"id": "2", "t": "b"}, {"id": "3", "t": "C"}, {"id": "5", "t": "e"}]});
        assert_eq!(
            merge(&base, &mine, &theirs),
            json!({"notes": [{"id": "1", "t": "A"}, {"id": "3", "t": "C"}, {"id": "5", "t": "e"}, {"id": "4", "t": "d"}]})
        );
        // deleted there, untouched here: stays deleted; deleted there, changed here: comes back
        let theirs = json!({"notes": []});
        let mine = json!({"notes": [{"id": "1", "t": "A"}, {"id": "2", "t": "b"}, {"id": "3", "t": "c"}]});
        assert_eq!(merge(&base, &mine, &theirs), json!({"notes": [{"id": "1", "t": "A"}]}));
    }

    #[test]
    fn first_save_without_a_known_file() {
        let theirs = json!({"projects": [{"id": "w2"}], "active": "w2"});
        let mine = json!({"projects": [{"id": "w1"}], "active": "w1"});
        assert_eq!(
            merge(&Value::Null, &mine, &theirs),
            json!({"projects": [{"id": "w2"}, {"id": "w1"}], "active": "w1"})
        );
    }
}
