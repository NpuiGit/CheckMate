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
}
