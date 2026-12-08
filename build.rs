use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target == "windows" {
        // pile du fil principal : 16 Mo (1 Mo par défaut sous Windows)
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            println!("cargo:rustc-link-arg-bins=-Wl,--stack,16777216");
        } else {
            println!("cargo:rustc-link-arg-bins=/STACK:16777216");
        }
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/checkmate.ico");
        res.set("ProductName", "CheckMate");
        res.set("FileDescription", "CheckMate - lecteur de vérification des sorties");
        if let Ok(tool) = std::env::var("WINDRES") {
            res.set_windres_path(&tool);
        }
        if let Err(e) = res.compile() {
            println!("cargo:warning=icône non intégrée : {e}");
        }
    }
    println!("cargo:rerun-if-changed=assets/checkmate.ico");
    // build de dev (workflow Dev build) : branche, commit et PR lus par option_env! dans dev_builds.rs
    for var in ["CHECKMATE_DEV_BRANCH", "CHECKMATE_DEV_SHA", "CHECKMATE_DEV_PR"] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    // clippy ne fait pas d'édition de liens : inutile de compiler OpenColorIO (la CI vérifie ainsi le code
    // Windows sans le C++ de MinGW)
    println!("cargo:rerun-if-env-changed=RUSTC_WORKSPACE_WRAPPER");
    let clippy = std::env::var("RUSTC_WORKSPACE_WRAPPER").is_ok_and(|w| w.contains("clippy-driver"));
    if !clippy {
        ocio::build();
    }
}

/// OpenColorIO compilé depuis ses sources (bibliothèque statique) et l'interface C de `native/ocio_shim.cpp`.
///
/// Les sources (tag `VERSION`) et leurs dépendances (yaml-cpp, expat, Imath, pystring, zlib, minizip-ng) sont
/// téléchargées (git, réseau) et compilées une fois par cible dans `target/ocio/<cible>/`, partagé par tous les
/// profils (environ 2 minutes la première fois ; cmake, git et un compilateur C++ sont nécessaires).
/// Variables :
/// - `CHECKMATE_OCIO_CACHE` : dossier où garder ces compilations à la place de `target/ocio` (cache de la CI) ;
/// - `CHECKMATE_OCIO_DIR` : installation déjà compilée (include/, lib/, ext/) à utiliser telle quelle ;
/// - `CHECKMATE_OCIO_SRC` : sources d'OpenColorIO déjà téléchargées (pas de git clone).
mod ocio {
    use super::*;

    const VERSION: &str = "v2.6.0";
    /// à augmenter quand les options de compilation ou les correctifs changent (recompilation)
    const REV: u32 = 1;
    const REPO: &str = "https://github.com/AcademySoftwareFoundation/OpenColorIO.git";
    /// bibliothèques à lier, dans l'ordre (OpenColorIO d'abord, ses dépendances ensuite)
    const LIBS: [&str; 6] = ["OpenColorIO", "yaml-cpp", "pystring", "Imath-3_2", "minizip-ng", "expat"];

    fn env(k: &str) -> Option<String> {
        println!("cargo:rerun-if-env-changed={k}");
        std::env::var(k).ok().filter(|v| !v.is_empty())
    }

    fn run(cmd: &mut Command, what: &str) {
        let st = cmd.status().unwrap_or_else(|e| panic!("OpenColorIO : {what} impossible à lancer ({e}) : {cmd:?}"));
        assert!(st.success(), "OpenColorIO : échec de {what} : {cmd:?}");
    }

    /// Dossier `target` : premier parent de OUT_DIR qui contient CACHEDIR.TAG (posé par cargo).
    fn target_dir(out: &Path) -> PathBuf {
        out.ancestors().find(|p| p.join("CACHEDIR.TAG").is_file()).map(Path::to_path_buf).unwrap_or_else(|| out.into())
    }

    /// Corrections des sources 2.6.0 pour MinGW (GCC) : chaque remplacement est fait une seule fois.
    fn patch(src: &Path) {
        let fixes = [
            // zlib 1.3.2 : l'alias « zlibstatic » ne vaut que pour MSVC (MinGW produit libzs.a)
            (
                "share/cmake/modules/install/InstallZLIB.cmake",
                "if(WIN32 AND NOT _ZLIB_STATIC_LIB_NAME STREQUAL \"zlibstatic\")",
                "if(MSVC AND NOT _ZLIB_STATIC_LIB_NAME STREQUAL \"zlibstatic\")",
            ),
            // libstdc++ n'a pas de constructeur std::ifstream(std::wstring) (extension MSVC)
            (
                "src/OpenColorIO/transforms/FileTransform.cpp",
                "        Platform::filenameToUTF(filepath), mode));",
                "        Platform::filenameToUTF(filepath).c_str(), mode));",
            ),
        ];
        for (file, from, to) in fixes {
            let p = src.join(file);
            let s = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            if s.contains(to) {
                continue;
            }
            assert!(s.contains(from), "OpenColorIO : correctif introuvable dans {file}");
            std::fs::write(&p, s.replace(from, to)).unwrap();
        }
    }

    /// Compile et installe OpenColorIO dans `root/install` si ce n'est pas déjà fait.
    fn build_ocio(root: &Path, target: &str, host: &str) -> PathBuf {
        let inst = root.join("install");
        if inst.join("ok").is_file() {
            return inst;
        }
        let src = match env("CHECKMATE_OCIO_SRC") {
            Some(s) => PathBuf::from(s),
            None => {
                let src = root.join("src");
                if !src.join("CMakeLists.txt").is_file() {
                    let _ = std::fs::remove_dir_all(&src);
                    run(
                        Command::new("git").args(["clone", "-q", "--depth", "1", "--branch", VERSION, REPO]).arg(&src),
                        "git clone",
                    );
                }
                src
            }
        };
        patch(&src);
        let bld = root.join("build");
        let _ = std::fs::remove_dir_all(&bld);
        std::fs::create_dir_all(&bld).unwrap();
        let mut cfg = Command::new("cmake");
        cfg.arg("-S").arg(&src).arg("-B").arg(&bld);
        cfg.args([
            "-DCMAKE_BUILD_TYPE=Release",
            "-DBUILD_SHARED_LIBS=OFF",
            "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
            "-DOCIO_BUILD_APPS=OFF",
            "-DOCIO_BUILD_TESTS=OFF",
            "-DOCIO_BUILD_GPU_TESTS=OFF",
            "-DOCIO_BUILD_DOCS=OFF",
            "-DOCIO_BUILD_PYTHON=OFF",
            "-DOCIO_BUILD_OPENFX=OFF",
            "-DOCIO_BUILD_JAVA=OFF",
            "-DOCIO_INSTALL_EXT_PACKAGES=ALL",
        ]);
        cfg.arg(format!("-DCMAKE_INSTALL_PREFIX={}", inst.display()));
        if target.contains("windows-gnu") && !host.contains("windows") {
            // compilation croisée Linux -> Windows avec MinGW
            let tc = root.join("mingw.cmake");
            let cc = env("CC_x86_64_pc_windows_gnu").unwrap_or_else(|| "x86_64-w64-mingw32-gcc".into());
            let cxx = env("CXX_x86_64_pc_windows_gnu").unwrap_or_else(|| "x86_64-w64-mingw32-g++".into());
            let rc = env("WINDRES").unwrap_or_else(|| "x86_64-w64-mingw32-windres".into());
            std::fs::write(
                &tc,
                format!(
                    "set(CMAKE_SYSTEM_NAME Windows)\nset(CMAKE_SYSTEM_PROCESSOR x86_64)\n\
                     set(CMAKE_C_COMPILER {cc})\nset(CMAKE_CXX_COMPILER {cxx})\nset(CMAKE_RC_COMPILER {rc})\n\
                     set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)\nset(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)\n\
                     set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)\nset(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)\n"
                ),
            )
            .unwrap();
            cfg.arg(format!("-DCMAKE_TOOLCHAIN_FILE={}", tc.display()));
        }
        run(&mut cfg, "la configuration CMake (cmake est-il installé ?)");
        let jobs = std::env::var("NUM_JOBS").unwrap_or_else(|_| "4".into());
        run(
            Command::new("cmake").arg("--build").arg(&bld).args(["--target", "install", "--parallel", &jobs]),
            "la compilation",
        );
        // dépendances compilées par OCIO, gardées à côté de l'installation
        let ext = inst.join("ext");
        std::fs::create_dir_all(&ext).unwrap();
        for e in std::fs::read_dir(bld.join("ext/dist/lib")).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "a" || x == "lib") {
                std::fs::copy(e.path(), ext.join(e.file_name())).unwrap();
            }
        }
        std::fs::write(inst.join("ok"), VERSION).unwrap();
        let _ = std::fs::remove_dir_all(&bld);
        inst
    }

    pub fn build() {
        println!("cargo:rerun-if-changed=native/ocio_shim.cpp");
        let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let target = std::env::var("TARGET").unwrap();
        let host = std::env::var("HOST").unwrap();
        let windows = target.contains("windows");
        let inst = match env("CHECKMATE_OCIO_DIR") {
            Some(d) => PathBuf::from(d),
            None => {
                let cache =
                    env("CHECKMATE_OCIO_CACHE").map(PathBuf::from).unwrap_or_else(|| target_dir(&out).join("ocio"));
                build_ocio(&cache.join(&target).join(format!("{VERSION}-{REV}")), &target, &host)
            }
        };
        let mut cc = cc::Build::new();
        cc.cpp(true).std("c++17").file("native/ocio_shim.cpp").include(inst.join("include")).warnings(false);
        if windows {
            // bibliothèque statique : pas de __declspec(dllimport)
            cc.define("OpenColorIO_SKIP_IMPORTS", None);
            // libstdc++ liée en statique plus bas : pas de libstdc++-6.dll à livrer
            cc.cpp_link_stdlib(None);
        }
        cc.compile("checkmate_ocio_shim");
        println!("cargo:rustc-link-search=native={}", inst.join("lib").display());
        println!("cargo:rustc-link-search=native={}", inst.join("ext").display());
        for l in LIBS {
            println!("cargo:rustc-link-lib=static={l}");
        }
        println!("cargo:rustc-link-lib=static={}", if windows { "zs" } else { "z" });
        if windows && target.contains("gnu") {
            // libstdc++ de MinGW, en statique
            let cxx = env("CXX_x86_64_pc_windows_gnu").unwrap_or_else(|| "x86_64-w64-mingw32-g++".into());
            let o = Command::new(&cxx).arg("-print-file-name=libstdc++.a").output().expect("g++ MinGW");
            let p = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
            if let Some(d) = p.parent() {
                println!("cargo:rustc-link-search=native={}", d.display());
            }
            println!("cargo:rustc-link-lib=static=stdc++");
        }
    }
}
