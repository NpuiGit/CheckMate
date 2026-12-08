fn main() {
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target == "windows" {
        // main thread stack: 16 MB (1 MB by default on Windows)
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
    // dev build (Dev build workflow): branch, commit and PR read by option_env! in dev_builds.rs
    for var in ["CHECKMATE_DEV_BRANCH", "CHECKMATE_DEV_SHA", "CHECKMATE_DEV_PR"] {
        println!("cargo:rerun-if-env-changed={var}");
    }
}
