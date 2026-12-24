//! Templates: the sub-folders of a project and their settings, without its name nor its root, to create other projects.
//!
//! The built-in one ("CheckMate") is in the program and read-only. The user's are JSON files in
//! `%APPDATA%\CheckMate\pipelines\`, exported and imported as they are. That folder also holds the pipeline profiles of
//! former versions (one tree per file): they are read as templates with a single sub-folder.

use crate::pipeline::Pipeline;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const BUILTIN_NAME: &str = "CheckMate";
/// Former names of the default profile.
const LEGACY_BUILTIN_NAMES: [&str; 1] = ["MTC"];
/// Profile that former versions wrote at the project root: offered as a starting template, never written.
pub const PROJECT_FILE: &str = "checkmate_pipeline.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub folders: Vec<Pipeline>,
    /// file of a template of the list
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

pub fn is_builtin_name(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case(BUILTIN_NAME) || LEGACY_BUILTIN_NAMES.contains(&name.trim())
}

pub fn builtin() -> Template {
    let shots = Pipeline::default();
    let assets = Pipeline::assets_from(&shots);
    let out = Pipeline::free_from(&shots, "OUT");
    Template { name: BUILTIN_NAME.into(), folders: vec![shots, assets, out], file: None }
}

/// Template of a former pipeline profile: one sub-folder, named after the folder of its shots.
pub fn from_profile(mut p: Pipeline) -> Template {
    let name = std::mem::take(&mut p.name);
    let dir = p.shots_dir(Path::new(""));
    p.name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "shots".into());
    Template { name, folders: vec![p], file: None }
}

pub fn dir() -> PathBuf {
    crate::annotations::data_dir().join("pipelines")
}

fn safe_file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || " -_().".contains(c) { c } else { '_' }).collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        "modele".into()
    } else {
        s
    }
}

pub fn file_in(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{}.json", safe_file_name(name)))
}

/// Place in the list of the template preselected for new projects (the built-in one if it is gone).
pub fn default_index(list: &[Template], name: &str) -> usize {
    list.iter().position(|t| t.name == name).unwrap_or(0)
}

/// Reads a template, or a pipeline profile of a former version.
pub fn read_file(path: &Path) -> Result<Template, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let bad = |e: serde_json::Error| crate::tf!("fichier de modèle invalide : {e}", "invalid template file: {e}");
    let v: serde_json::Value = serde_json::from_str(&text).map_err(bad)?;
    let mut t = if v.get("folders").is_some() {
        serde_json::from_value::<Template>(v).map_err(bad)?
    } else {
        from_profile(serde_json::from_value::<Pipeline>(v).map_err(bad)?)
    };
    if t.folders.is_empty() {
        return Err(crate::i18n::tr("ce modèle ne contient aucun sous-dossier").into());
    }
    if t.name.trim().is_empty() {
        t.name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "?".into());
    }
    Ok(t)
}

pub fn write_file(t: &Template, path: &Path) -> Result<(), String> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let text = serde_json::to_string_pretty(t).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// The built-in template, then the user's.
pub fn list() -> Vec<Template> {
    list_in(&dir())
}

fn list_in(dir: &Path) -> Vec<Template> {
    let mut out = vec![builtin()];
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect())
        .unwrap_or_default();
    files.sort();
    for f in files {
        match read_file(&f) {
            // default profile of a former version: its changes were kept as a template by the migration
            Ok(t) if is_builtin_name(&t.name) => {}
            Ok(t) => out.push(Template { file: Some(f), ..t }),
            Err(e) => log::warn!("template {} ignored: {e}", f.display()),
        }
    }
    out
}

/// Saves a template, in place of `old` if given (replaced or renamed).
pub fn save(t: &Template, old: Option<&Template>) -> Result<(), String> {
    let path = file_in(&dir(), &t.name);
    let old = old.and_then(|o| o.file.as_ref());
    if path.exists() && old.is_none_or(|o| !same_file(o, &path)) {
        return Err(crate::i18n::tr("un autre modèle utilise déjà ce nom de fichier").into());
    }
    write_file(t, &path)?;
    match old {
        Some(o) if !same_file(o, &path) => std::fs::remove_file(o).map_err(|e| e.to_string()),
        _ => Ok(()),
    }
}

/// Same file, whatever the case (Windows).
fn same_file(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

pub fn delete(t: &Template) -> Result<(), String> {
    t.file.as_ref().map(|f| std::fs::remove_file(f).map_err(|e| e.to_string())).unwrap_or(Ok(()))
}

/// Profile left at a project root by a former version, if any (reads the server: call it in the background).
pub fn at_root(root: &Path) -> Option<Template> {
    if root.as_os_str().is_empty() {
        return None;
    }
    // the chosen path can be WORK or WORK/shots: go up two levels at most
    let f = root.ancestors().take(3).map(|d| d.join(PROJECT_FILE)).find(|f| f.is_file())?;
    match read_file(&f) {
        Ok(t) => Some(t),
        Err(e) => {
            log::warn!("{} : {e}", f.display());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp_dir;
    use super::*;

    #[test]
    fn former_profiles_are_read_as_templates() {
        let dir = temp_dir("former");
        let old = Pipeline {
            name: "Studio B".into(),
            tree: "prod/sequences/{shot}/{dept}".into(),
            version_depth: 3,
            ..Pipeline::default()
        };
        std::fs::write(dir.join("Studio B.json"), serde_json::to_string(&old).unwrap()).unwrap();
        // the former default profile isn't listed twice
        let def = Pipeline { name: "CheckMate".into(), ..Pipeline::default() };
        std::fs::write(dir.join("CheckMate.json"), serde_json::to_string(&def).unwrap()).unwrap();
        std::fs::write(dir.join("broken.json"), "{").unwrap();
        let l = list_in(&dir);
        assert_eq!(l.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["CheckMate", "Studio B"]);
        assert_eq!(l[1].folders.len(), 1);
        assert_eq!((l[1].folders[0].name.as_str(), l[1].folders[0].version_depth), ("sequences", 3));
    }

    #[test]
    fn builtin_has_the_deliveries() {
        let t = builtin();
        assert_eq!(t.folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["shots", "assets", "OUT"]);
        assert_eq!(t.folders.iter().map(|f| f.is_free()).collect::<Vec<_>>(), [false, false, true]);
    }

    #[test]
    fn default_template_falls_back_to_the_builtin_one() {
        let l = [builtin(), Template { name: "Film".into(), ..builtin() }];
        assert_eq!((default_index(&l, "Film"), default_index(&l, "gone"), default_index(&l, "")), (1, 0, 0));
    }

    #[test]
    fn templates_keep_every_folder() {
        let dir = temp_dir("roundtrip_template");
        let t = Template { name: "Studio / A".into(), ..builtin() };
        let f = file_in(&dir, &t.name);
        write_file(&t, &f).unwrap();
        assert_eq!(read_file(&f).unwrap(), t);
    }
}
