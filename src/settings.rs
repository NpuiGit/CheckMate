//! Settings remembered between launches: %APPDATA%/CheckMate/settings.json

use crate::userfile::{self, Disk};
use serde_json::{Map, Value};
use std::path::PathBuf;

pub struct Settings {
    path: PathBuf,
    map: Map<String, Value>,
    /// values as last loaded or saved here: what differs from them is what this window changed
    base: Map<String, Value>,
    dirty: bool,
    /// `settings.json` was there when loaded (false on a fresh install).
    existed: bool,
    /// why the file couldn't be used (locked or damaged): default settings, message to show
    problem: Option<String>,
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(crate::annotations::data_dir().join("settings.json"))
    }
    pub fn load_from(path: PathBuf) -> Self {
        let mut s =
            Settings { existed: path.exists(), path, map: Map::new(), base: Map::new(), dirty: false, problem: None };
        let e = match userfile::read(&s.path) {
            Disk::Missing => return s,
            Disk::Unreadable(e) => e.to_string(),
            Disk::Text(t) => match serde_json::from_str(&t) {
                Ok(m) => {
                    s.map = m;
                    s.base = s.map.clone();
                    return s;
                }
                Err(e) => e.to_string(),
            },
        };
        log::warn!("settings: {} unreadable: {e}", s.path.display());
        s.problem = Some(e);
        s
    }
    /// Message to show when the file is there but couldn't be used.
    pub fn problem(&self) -> Option<String> {
        self.problem.as_ref().map(|e| {
            crate::tf!(
                "Les réglages n'ont pas pu être lus :\n{}\n{e}\n\nCheckMate démarre avec les réglages par défaut. Un fichier abîmé est gardé à côté du nouveau.",
                "The settings could not be read:\n{}\n{e}\n\nCheckMate starts with the default settings. A damaged file is kept next to the new one.",
                self.path.display()
            )
        })
    }
    /// `settings.json` existed when these settings were loaded.
    pub fn existed(&self) -> bool {
        self.existed
    }
    pub fn get_str(&self, k: &str, def: &str) -> String {
        self.map.get(k).and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| def.to_string())
    }
    pub fn get_bool(&self, k: &str, def: bool) -> bool {
        self.map.get(k).and_then(|v| v.as_bool()).unwrap_or(def)
    }
    pub fn get_f64(&self, k: &str, def: f64) -> f64 {
        self.map.get(k).and_then(|v| v.as_f64()).unwrap_or(def)
    }
    pub fn get_i64(&self, k: &str, def: i64) -> i64 {
        self.map.get(k).and_then(|v| v.as_i64()).unwrap_or(def)
    }
    pub fn get_value(&self, k: &str) -> Option<&Value> {
        self.map.get(k)
    }
    pub fn set<V: Into<Value>>(&mut self, k: &str, v: V) {
        let v = v.into();
        if self.map.get(k) != Some(&v) {
            self.map.insert(k.to_string(), v);
            self.dirty = true;
        }
    }
    /// Writes what changed here over the file as it is now (another window may have saved its own changes).
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let _lock = userfile::lock(&self.path);
        let mine = Value::Object(self.map.clone());
        let out = match userfile::read(&self.path) {
            Disk::Missing => mine,
            Disk::Text(t) => match serde_json::from_str::<Map<String, Value>>(&t) {
                Ok(theirs) => userfile::merge(&Value::Object(self.base.clone()), &mine, &Value::Object(theirs)),
                Err(_) => match userfile::set_aside(&self.path) {
                    Ok(_) => mine,
                    Err(e) => return log::warn!("settings not saved: {e}"),
                },
            },
            // still `dirty`: tried again at the next save
            Disk::Unreadable(e) => return log::warn!("settings not saved: {e}"),
        };
        let Ok(text) = serde_json::to_string_pretty(&out) else { return };
        match userfile::write(&self.path, &text) {
            Ok(()) => {
                self.base = self.map.clone();
                self.dirty = false;
            }
            Err(e) => log::warn!("settings not saved: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("checkmate_settings_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("settings.json")
    }

    #[test]
    fn two_windows_keep_each_other_s_changes() {
        let f = file("two");
        std::fs::write(&f, r#"{"lang": "fr", "fps": "24"}"#).unwrap();
        let (mut a, mut b) = (Settings::load_from(f.clone()), Settings::load_from(f.clone()));
        a.set("validated_versions", serde_json::json!(["x"]));
        a.save();
        b.set("fps", "25");
        b.set("validated_versions", serde_json::json!(["y"]));
        b.save();
        a.set("lang", "en");
        a.save();
        let s = Settings::load_from(f);
        assert_eq!((s.get_str("lang", ""), s.get_str("fps", "")), ("en".into(), "25".into()));
        assert_eq!(s.get_value("validated_versions"), Some(&serde_json::json!(["x", "y"])));
    }

    #[test]
    fn damaged_file_is_kept_aside() {
        let f = file("damaged");
        std::fs::write(&f, r#"{"lang": "fr", "#).unwrap();
        let mut s = Settings::load_from(f.clone());
        assert!(s.existed() && s.problem().is_some());
        s.set("lang", "en");
        s.save();
        assert_eq!(Settings::load_from(f.clone()).get_str("lang", ""), "en");
        let kept: Vec<_> = std::fs::read_dir(f.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("unreadable"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read_to_string(kept[0].path()).unwrap(), r#"{"lang": "fr", "#);
    }
}
