# Développement

## Prérequis

- Rust stable (`rustup`), édition 2021.
- Pour compiler l'exe Windows depuis Linux : `rustup target add x86_64-pc-windows-gnu` et les paquets
  `gcc-mingw-w64-x86-64` et `binutils-mingw-w64-x86-64` (ou tout `mingw-w64`).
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
assets/           icônes, logo, table couleur précalculée (ocio_bake.bin), intégrés à l'exe
packaging/        installateur Windows (NSIS), script d'assemblage, profils pipeline d'exemple
docs/             documentation
.github/          CI, Release, modèle de PR, Dependabot, CODEOWNERS
build.rs          ressources Windows (icône, pile)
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
| `color.rs` | couleur OCIO / ACES précalculée (`assets/ocio_bake.bin`) |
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

`assets/ocio_bake.bin` contient la config OCIO ACES studio (ACES 2.0) précalculée (PyOpenColorIO 2.6).
Le script qui la génère (`tools/bake_ocio.py`, cité dans `src/color.rs`) n'est pas encore dans le dépôt :
ne modifiez pas ce fichier à la main.
