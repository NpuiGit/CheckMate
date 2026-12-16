//! Settings remembered between launches: %APPDATA%/CheckMate/settings.json

use serde_json::{Map, Value};
use std::path::PathBuf;

pub struct Settings {
    path: PathBuf,
    map: Map<String, Value>,
    dirty: bool,
    /// `settings.json` was there when loaded (false on a fresh install).
    existed: bool,
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(crate::annotations::data_dir().join("settings.json"))
    }
    pub fn load_from(path: PathBuf) -> Self {
        let existed = path.exists();
        let map = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Settings { path, map, dirty: false, existed }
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
    pub fn remove(&mut self, k: &str) {
        if self.map.remove(k).is_some() {
            self.dirty = true;
        }
    }
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(s) = serde_json::to_string_pretty(&Value::Object(self.map.clone())) {
            let tmp = self.path.with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() && std::fs::rename(&tmp, &self.path).is_ok() {
                self.dirty = false;
            }
        }
    }
}
