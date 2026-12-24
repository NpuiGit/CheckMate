//! First launch with projects: the path, the profile and the browser state of the former settings become the first
//! project. The former files are left as they are.

use super::{templates, Project, Store, View};
use crate::pipeline::Pipeline;
use crate::settings::Settings;
use std::path::Path;

/// Departments and image extensions added to the default profile after its first version. Former versions added each of
/// them once to a saved default profile, and noted it with a marker file.
const ADDED_DEPT: &str = "edit_cut";
const ADDED_EXT: [&str; 2] = ["hdr", "webp"];

/// Default profile of a former version, if the user changed it.
fn changed_builtin(dir: &Path) -> Option<Pipeline> {
    for name in [templates::BUILTIN_NAME, "MTC"] {
        let Ok(text) = std::fs::read_to_string(templates::file_in(dir, name)) else { continue };
        // still as CheckMate wrote it
        if std::fs::read_to_string(dir.join(".CheckMate.default")).is_ok_and(|m| m == text) {
            return None;
        }
        let Ok(mut p) = serde_json::from_str::<Pipeline>(&text) else { continue };
        if !templates::is_builtin_name(&p.name) {
            continue;
        }
        let def = Pipeline::default();
        p.name = def.name.clone();
        for e in ADDED_EXT {
            if !dir.join(format!(".ajout_ext_{e}")).exists() && !p.image_ext.iter().any(|x| x.eq_ignore_ascii_case(e)) {
                p.image_ext.push(e.into());
            }
        }
        if !dir.join(format!(".ajout_{ADDED_DEPT}")).exists() && p.dept(ADDED_DEPT).is_none() {
            p.departments.extend(def.dept(ADDED_DEPT).cloned());
            p.departments.sort_by_key(|d| d.name.to_lowercase());
        }
        return (p != def).then_some(p);
    }
    None
}

/// Sub-folders of the first project: the former profile's tree, and the assets if it follows the default layout.
fn folders(shots: Pipeline) -> Vec<Pipeline> {
    let mut l = templates::from_profile(shots).folders;
    if l[0].tree.replace('\\', "/").eq_ignore_ascii_case(&Pipeline::default().tree) {
        l.push(Pipeline::assets_from(&l[0]));
    }
    l
}

pub fn from_settings(st: &Settings, dir: &Path) -> Store {
    let mut store = Store::default();
    let changed = changed_builtin(dir);
    if let Some(p) = &changed {
        let t = templates::Template {
            name: crate::i18n::tr("CheckMate (modifié)").into(),
            folders: folders(p.clone()),
            file: None,
        };
        let f = templates::file_in(dir, &t.name);
        if !f.exists() {
            if let Err(e) = templates::write_file(&t, &f) {
                log::warn!("template {} not written: {e}", f.display());
            }
        }
    }
    let root = st.get_str("root", "");
    let root = super::clean_path(&root);
    if root.is_empty() {
        return store;
    }
    let active = st.get_str("pipeline/active", templates::BUILTIN_NAME);
    // same choice as before: the file at the project root, then the active profile
    let list = templates::at_root(Path::new(root)).map(|t| t.folders).or_else(|| {
        if templates::is_builtin_name(&active) {
            return None;
        }
        templates::read_file(&templates::file_in(dir, &active)).ok().map(|t| t.folders)
    });
    let shots = list.and_then(|l| l.into_iter().next()).or(changed).unwrap_or_default();
    let mut p = Project::new("", root, folders(shots));
    p.name = p
        .root_path()
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| crate::i18n::tr("Projet").into());
    let strings = |k: &str| -> Vec<String> {
        let v = st.get_value(k).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        v.iter().filter_map(|x| x.as_str().map(String::from)).collect()
    };
    let split =
        |k: &str| -> Vec<String> { st.get_str(k, "").split(',').filter(|s| !s.is_empty()).map(String::from).collect() };
    let mut known = split("filter/known");
    if known.is_empty() {
        // settings from before "filter/known": only the department added since then is new
        known = p.folders[0].dept_names().into_iter().filter(|d| d != ADDED_DEPT).collect();
    }
    let view = View {
        expanded: strings("layout/expanded"),
        collapsed_depts: strings("layout/collapsed_depts")
            .iter()
            .filter_map(|x| x.split_once('|').map(|(a, b)| (a.into(), b.into())))
            .collect(),
        depts: (st.get_str("filter/depts", "__all__") != "__all__").then(|| split("filter/depts")),
        known,
        filter_active: st.get_bool("filter/active", false),
        ..Default::default()
    };
    p.views.insert(p.folder.clone(), view);
    log::info!("projects: first project \"{}\" from the former settings", p.name);
    store.add(p);
    store
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp_dir;
    use super::*;

    fn settings(dir: &Path, v: serde_json::Value) -> Settings {
        let f = dir.join("settings.json");
        std::fs::write(&f, v.to_string()).unwrap();
        Settings::load_from(f)
    }

    #[test]
    fn path_and_state_become_the_first_project() {
        let dir = temp_dir("migrate_plain");
        let st = settings(
            &dir,
            serde_json::json!({"root": "\"/srv/film/WORK/shots\"", "layout/expanded": ["0010"],
                "layout/collapsed_depts": ["0010|fx"], "filter/depts": "labo,fx", "filter/active": true}),
        );
        let s = from_settings(&st, &dir);
        let p = s.active().unwrap();
        assert_eq!((p.name.as_str(), p.root.as_str()), ("film", "/srv/film"));
        // same sub-folders as before: OUT is only for new projects
        assert_eq!(p.folders, templates::builtin().folders[..2]);
        let v = &p.views["shots"];
        assert_eq!(v.expanded, ["0010"]);
        assert_eq!(v.collapsed_depts, [("0010".to_string(), "fx".to_string())]);
        let (on, active) = v.filter(&p.folders[0].dept_names());
        assert_eq!((on, active), (vec!["edit_cut".to_string(), "fx".into(), "labo".into()], true));
    }

    #[test]
    fn no_path_no_project() {
        let dir = temp_dir("migrate_empty");
        assert!(from_settings(&settings(&dir, serde_json::json!({})), &dir).list.is_empty());
    }

    #[test]
    fn changed_default_profile_is_kept_as_a_template() {
        let dir = temp_dir("migrate_changed");
        let mine = Pipeline { name: "CheckMate".into(), version_depth: 4, ..Pipeline::default() };
        std::fs::write(dir.join("CheckMate.json"), serde_json::to_string(&mine).unwrap()).unwrap();
        let s = from_settings(&settings(&dir, serde_json::json!({"root": "/srv/film"})), &dir);
        assert_eq!(s.list[0].folders[0].version_depth, 4);
        let t = templates::read_file(&dir.join("CheckMate (modifié).json"))
            .or_else(|_| templates::read_file(&dir.join("CheckMate (modified).json")))
            .unwrap();
        assert_eq!(t.folders[0].version_depth, 4);
        assert_eq!(t.folders[1].name, "assets");
    }

    #[test]
    fn untouched_default_profile_gives_the_built_in_settings() {
        let dir = temp_dir("migrate_untouched");
        // written by an older CheckMate, without "webp"
        let mut old = Pipeline { name: "CheckMate".into(), ..Pipeline::default() };
        old.image_ext.retain(|e| e != "webp");
        let text = serde_json::to_string_pretty(&old).unwrap();
        std::fs::write(dir.join("CheckMate.json"), &text).unwrap();
        std::fs::write(dir.join(".CheckMate.default"), &text).unwrap();
        let s = from_settings(&settings(&dir, serde_json::json!({"root": "/srv/film"})), &dir);
        assert_eq!(s.list[0].folders, templates::builtin().folders[..2]);
    }

    #[test]
    fn profile_at_the_root_wins_then_the_active_one() {
        let dir = temp_dir("migrate_profiles");
        let root = dir.join("film");
        std::fs::create_dir_all(&root).unwrap();
        let studio = Pipeline { name: "Studio B".into(), tree: "seq/{shot}/{dept}".into(), ..Pipeline::default() };
        std::fs::write(dir.join("Studio B.json"), serde_json::to_string(&studio).unwrap()).unwrap();
        let st = settings(&dir, serde_json::json!({"root": root.to_string_lossy(), "pipeline/active": "Studio B"}));
        let s = from_settings(&st, &dir);
        assert_eq!(s.list[0].folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["seq"]);
        let own = Pipeline { version_depth: 1, ..Pipeline::default() };
        std::fs::write(root.join(templates::PROJECT_FILE), serde_json::to_string(&own).unwrap()).unwrap();
        let s = from_settings(&st, &dir);
        assert_eq!((s.list[0].folders[0].name.as_str(), s.list[0].folders[0].version_depth), ("shots", 1));
    }
}
