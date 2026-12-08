# Développement

## Prérequis

- Rust stable (`rustup`), édition 2021.
- `cmake`, `git`, un compilateur C++17 et le réseau au premier build : `build.rs` télécharge et compile
  OpenColorIO (voir [Couleur](#couleur)).
- Pour compiler l'exe Windows depuis Linux : `rustup target add x86_64-pc-windows-gnu` et les paquets
  `gcc-mingw-w64-x86-64`, `g++-mingw-w64-x86-64` et `binutils-mingw-w64-x86-64` (ou tout `mingw-w64`).
- Pour lancer depuis les sources : `ffmpeg` et `ffprobe` dans le `PATH` (ou dans un dossier `ffmpeg/` à côté de
  l'exécutable) pour les QuickTime et l'export vidéo.

## Compiler et tester

```bash
cargo build --release                       # poste de développement (Linux ou Windows)
cargo test                                  # tests unitaires (couleur, scan, pipeline, conversion YUV)
cargo run --release                         # lancer CheckMate
```

Exe Windows depuis Linux (c'est ce que font la CI et la Release) :

```bash
WINDRES=x86_64-w64-mingw32-windres cargo build --release --target x86_64-pc-windows-gnu
```

`WINDRES` permet d'intégrer l'icône `assets/checkmate.ico` ; le linker MinGW est réglé dans `.cargo/config.toml`.
`build.rs` passe aussi la pile du fil principal à 16 Mo sous Windows.

Qualité du code (bloquante dans la CI, voir [ci-cd.md](ci-cd.md)) :

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Le style est fixé par `rustfmt.toml` (lignes de 120 colonnes) et tout le code y est conforme : lancez `cargo fmt`
avant de committer.

## Organisation du dépôt

```
src/              code Rust (un module par sujet, voir ci-dessous)
assets/           icônes, logo, intégrés à l'exe
packaging/        installateur Windows (NSIS), script d'assemblage, profils pipeline d'exemple
docs/             documentation
.github/          CI, Release, modèle de PR, Dependabot, CODEOWNERS
native/           interface C++ vers OpenColorIO (ocio_shim.cpp)
build.rs          ressources Windows (icône, pile), compilation d'OpenColorIO et de native/
```

## Architecture du code

| Module | Rôle |
|---|---|
| `main.rs` | point d'entrée, fenêtre eframe / wgpu, journal et capture des plantages |
| `app.rs` | état de l'application : versions chargées, lecture, couleur, cache, session |
| `ui.rs` | interface : menus, navigateur, en-tête A / B, barre de comparaison, viewer, lecture, notes |
| `settings.rs`, `settings_ui.rs` | réglages mémorisés (`settings.json`) et fenêtre Réglages |
| `scanner.rs` | lecture de l'arborescence projet et détection des séquences (en tâche de fond) |
| `pipeline.rs` | profils pipeline (arborescence, départements, nomenclature) |
| `readers.rs` | décodage EXR / JPG / PNG / TIFF et métadonnées |
| `movie.rs`, `audio.rs` | QuickTime / MP4 via ffprobe / ffmpeg ; son via cpal |
| `cache.rs` | cache mémoire des frames décodées, fils de décodage, budget mémoire |
| `color.rs`, `color_ocio.rs` | couleur OCIO / ACES : choix de la config (Réglages), détection de l'entrée, conversions échantillonnées depuis OpenColorIO (`ocio.rs`, `native/ocio_shim.cpp`) |
| `color_ocio.rs`, `ocio.rs` | config OCIO externe : lecture par OpenColorIO (`native/ocio_shim.cpp`) et échantillonnage en courbes / LUT 3D |
| `gpu.rs`, `viewer.wgsl`, `unpack.rs` | rendu du viewer sur la carte graphique, conversions YUV / RGB, zébras ; correction couleur dans le shader (`grade`), même calcul sur le processeur dans `color::Grade` (copie, export) |
| `timeline.rs` | barre de temps |
| `annotations.rs`, `export.rs` | annotations par frame, notes, export de la review |
| `export_ui.rs` | export vidéo (fenêtre et encodage ffmpeg) |
| `dragout.rs` | glisser un média vers l'Explorateur Windows |
| `updater.rs`, `updater_ui.rs` | mises à jour : Releases GitHub (ureq, TLS du système), jeton, téléchargement, installateur ; fenêtre et réglages |
| `dev_builds.rs`, `dev_builds_ui.rs` | builds de dev des PR : artefacts GitHub Actions, téléchargement, lancement à côté ; fenêtre Aide > Builds de dev |
| `icons.rs` | icônes vectorielles |
| `i18n.rs`, `i18n_en.rs` | langue de l'interface et traductions anglaises |

Les commentaires et les messages de commit sont en français.

## Textes de l'interface

Les textes sont écrits **en français** directement dans le code. Chaque nouveau texte doit avoir sa traduction
anglaise dans `src/i18n_en.rs` (la clé est le texte français exact). `tr("…")` renvoie la traduction, `tf!`
choisit entre deux gabarits de `format!`.

## Données utilisateur

Tout ce que CheckMate mémorise est dans `%APPDATA%\CheckMate\` (`~/.local/share/CheckMate` hors Windows) :
`settings.json`, `annotations\`, `pipelines\`, `checkmate.log`, `crash.log`. Le jeton GitHub des mises à jour est
dans le Gestionnaire d'identification de Windows (hors Windows : fichier `github_token`, droits 600). Le format des annotations est celui
de CheckMate 0.1 : ne le cassez pas sans migration.

## Couleur

Toute config, l'intégrée (`ocio://studio-config-latest`) comme une config externe (Réglages > Général > Config
couleur), est lue par **OpenColorIO 2.6**, lié en statique.
`build.rs` clone le tag d'OCIO, applique deux correctifs pour MinGW, le compile avec CMake (dépendances
téléchargées par OCIO : yaml-cpp, expat, Imath, pystring, zlib, minizip-ng), une fois par cible, dans
`target/ocio/<cible>/` (environ 2 minutes, partagé par tous les profils), puis compile `native/ocio_shim.cpp`
(petite interface C appelée par `src/ocio.rs`). Variables utiles : `CHECKMATE_OCIO_CACHE` (dossier de ces
compilations, utilisé par la CI), `CHECKMATE_OCIO_DIR` (installation d'OCIO déjà compilée), `CHECKMATE_OCIO_SRC`
(sources déjà téléchargées). Pour changer de version ou d'options, modifier `VERSION` / `REV` dans `build.rs`.

Sous clippy (`RUSTC_WORKSPACE_WRAPPER` contient `clippy-driver`), `build.rs` ne compile pas OpenColorIO : clippy
n'édite pas les liens, la CI vérifie ainsi le code Windows sans MinGW.

OCIO ne tourne pas pendant l'affichage : `color_ocio.rs` ramène chaque entrée à « courbe 1D puis matrice » vers le
rôle `scene_linear` (sinon LUT 3D complète par view), chaque view à « matrice puis courbe d'écran » (mode 1 du
shader, exact) ou à une LUT 3D 65³ indexée en ACEScct (mode 3). Une entrée non séparable (HLG, ACEScc, ADX, LUT 3D)
a une LUT complète par view, mise en forme par sa réponse neutre. La matrice `m_ref` de chaque slot donne la valeur
linéaire de référence, mesurée par les zébras. Les LUT de view sont calculées en fond au lancement (`warm_up`), les
autres au premier usage ; le cache de processeurs d'OCIO est vidé ensuite. Les tests de `color_ocio.rs` comparent
le résultat à OCIO appliqué pixel par pixel sur la config ACES studio d'OCIO ; `perf_audit` (ignoré, à lancer avec
`cargo test --release perf_audit -- --ignored --nocapture`) mesure analyse, LUT et mémoire.
