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
docs/             documentation (captures d'écran dans docs/images/)
tools/            scripts annexes (projet de démonstration pour les captures)
.github/          CI, Release, modèle de PR, Dependabot, CODEOWNERS
build.rs          ressources Windows (icône, pile)
```

## Architecture du code

| Module | Rôle |
|---|---|
| `main.rs` | point d'entrée, fenêtre eframe / wgpu, journal et capture des plantages |
| `app/` | état de l'application et sa logique, un sujet par fichier (voir ci-dessous) |
| `ui/` | interface, une zone par fichier (voir ci-dessous) |
| `settings.rs`, `settings_ui.rs` | réglages mémorisés (`settings.json`) et fenêtre Réglages |
| `scanner.rs` | lecture de l'arborescence projet et détection des séquences (en tâche de fond) |
| `pipeline.rs` | profils pipeline (arborescence, départements, nomenclature) |
| `readers.rs` | décodage EXR / JPG / PNG / TIFF et métadonnées |
| `movie.rs`, `audio.rs` | QuickTime / MP4 via ffprobe / ffmpeg ; son via cpal |
| `cache.rs` | cache mémoire des frames décodées, fils de décodage, budget mémoire |
| `color.rs` | couleur OCIO / ACES précalculée (`assets/ocio_bake.bin`) |
| `scopes.rs` | scopes (parade, waveform, vecteurscope, histogramme) calculés sur le processeur à partir de l'image affichée échantillonnée |
| `gpu.rs`, `viewer.wgsl`, `unpack.rs` | rendu du viewer sur la carte graphique, conversions YUV / RGB, zébras ; correction couleur dans le shader (`grade`), même calcul sur le processeur dans `color::Grade` (copie, export) |
| `timeline.rs` | barre de temps |
| `annotations.rs` | annotations par frame, notes, statut |
| `render.rs` | rendu de la vue sur le processeur (modes A / B, superposition), annotations et n° de frame dessinés sur l'image : copie, export de la review, export vidéo |
| `export_ui.rs` | export vidéo (fenêtre et encodage ffmpeg) |
| `dragout.rs` | glisser un média vers l'Explorateur Windows |
| `updater.rs`, `updater_ui.rs` | mises à jour : Releases GitHub (ureq, TLS du système, sans jeton), téléchargement, installateur ; fenêtre et réglages |
| `dev_builds.rs`, `dev_builds_ui.rs` | builds de dev des PR : préversion GitHub `dev-builds`, téléchargement, lancement à côté ; fenêtre Aide > Builds de dev |
| `icons.rs` | icônes vectorielles |
| `i18n/` | langue de l'interface (`tr`, `tf!`) ; traductions anglaises dans `i18n/en/`, une table par zone |

Les modules de données (`scanner`, `pipeline`, `readers`, `movie`, `cache`, `color`, `annotations`, `render`)
ne dépendent ni d'egui ni de `App` : ils reçoivent ce dont ils ont besoin en paramètre (par exemple un `Snap`
pour `render`, une fonction de réveil pour le cache). Gardez-les ainsi : c'est ce qui permet de les tester
seuls et, plus tard, de les sortir dans une bibliothèque.

### L'état de l'application (`src/app/`)

`App` (dans `app/mod.rs`) garde l'état partagé : réglages, cache, annotations, clips `a` / `b`, canal des
tâches de fond (`poll_background`), fenêtres ouvertes. Le reste est rangé par sujet, dans un champ de `App` dont la
structure est définie avec les méthodes de `App` qui s'en occupent :

| Fichier | Champ de `App` | Contenu |
|---|---|---|
| `browser.rs` | `browser: BrowserState` | scan de la racine, shots, arbre déplié, sélection, filtres, validation |
| `drag_out.rs` | `dragout: DragOutState` | glisser une version vers l'Explorateur |
| `media.rs` | — | préparation des séquences en tâche de fond, chargement d'une version, ouvertures en attente |
| `meta.rs` | `meta: MediaInfo` | fenêtres d'infos et de métadonnées |
| `playback.rs` | `play: Playback` | frame courante, plage, entrée / sortie, cadence, timecode, timeline |
| `compare.rs` | `cmp: Compare` | choix de B, modes A / B, wipe, superposition, différence |
| `view.rs` | `view: ViewState` | zoom, pan, canaux, HUD, zébras, taille des slots, pixel aspect ratio |
| `colors.rs` | `cc: ColorCorrection` | espace d'entrée, view, display, AOV, cache 8 bits, correction couleur |
| `sound.rs` | `audio: AudioState` | pistes son, source, volume |
| `annot.rs` | `annot: AnnotTools`, `notes: NotesState` | outils d'annotation, formes, notes |
| `probe.rs` | `probe: Probe` | pipette et loupe |
| `review.rs` | — | vue actuelle décrite pour `render` (`snap`), images de A / B, copie de la vue, export de la review |
| `session.rs` | `layout: Layout` | panneaux, largeurs, plein écran ; session mémorisée et reprise |
| `diagnostic.rs` | — | diagnostic de vitesse |

Comme dans `ui/`, chaque fichier commence par `use super::*;` ; les méthodes internes sont `pub(super)`.

### Ajouter une fonction

Une nouvelle fonction de l'application va de préférence dans ses propres fichiers plutôt que dans les
fichiers existants :

- son état dans une structure à elle, ajoutée comme champ de `App` (sur le modèle de `updater` ou `probe`),
  avec ses méthodes dans `src/app/<sujet>.rs`, ou dans un module à part comme `updater.rs` si elle ne dépend
  presque pas du reste ;
- son interface dans `src/ui/<sujet>.rs` (ou un `<sujet>_ui.rs` pour une fenêtre à part), appelée depuis
  `ui::draw` ou la barre d'outils ;
- ses traductions dans la table de sa zone sous `src/i18n/en/`, ou dans une table à elle.

Ainsi une PR touche surtout ses fichiers à elle, et deux branches en cours se gênent moins.

### L'interface (`src/ui/`)

`ui/mod.rs` garde la mise en page générale (`draw`) et les constantes partagées (couleurs, `SEP`…). Chaque zone
de l'interface a son fichier :

| Fichier | Zone |
|---|---|
| `browser.rs` | navigateur : arbre des shots / départements / versions, filtres, détails |
| `drag_out.rs` | glisser une version vers l'Explorateur, choix du média |
| `drop.rs` | fichiers déposés sur la fenêtre |
| `menus.rs` | barre de menus, choix de dossiers et de fichiers |
| `shortcuts.rs` | raccourcis clavier |
| `header.rs` | en-tête A / B (blocs des slots) |
| `compare.rs` | barre de comparaison |
| `transport.rs` | barre de lecture, son, texte d'état |
| `toolbar.rs` | barre d'outils de droite et ses menus |
| `overlays.rs` | fenêtres d'infos, de métadonnées, de correction couleur |
| `viewer.rs` | viewer : zoom, pan, wipe, dessin des annotations |
| `hud.rs`, `loupe.rs` | HUD et menu PAR ; loupe de la pipette |
| `notes.rs` | panneau des notes |
| `dialogs.rs` | dialogues, toast, fenêtres flottantes (`show_win`) |

Chaque sous-module commence par `use super::*;` et voit ainsi les imports et constantes de `ui/mod.rs` ; ses
fonctions sont `pub(super)` (visibles dans tout `ui`), ou `pub` si un autre module de l'application s'en sert.
Une nouvelle zone de l'interface va dans un nouveau fichier plutôt qu'au bout d'un fichier existant.

Les commentaires et les messages de commit sont en français.

## Textes de l'interface

Les textes sont écrits **en français** directement dans le code. Chaque nouveau texte doit avoir sa traduction
anglaise dans `src/i18n/en/` (la clé est le texte français exact). `tr("…")` renvoie la traduction, `tf!`
choisit entre deux gabarits de `format!`.

Les traductions sont rangées par zone, pour que deux PR n'ajoutent pas leurs lignes au même endroit :

| Table | Zone |
|---|---|
| `browser.rs` | navigateur, glisser vers l'Explorateur |
| `header.rs` | en-tête A / B, comparaison, couleur (entrée, view, display, AOV) |
| `playback.rs` | barre de lecture, son, timeline |
| `viewer.rs` | viewer, HUD, pipette, loupe |
| `toolbar.rs` | barre d'outils de droite, fenêtres d'infos / métadonnées / correction couleur, annotations, notes |
| `settings.rs`, `export.rs`, `updater.rs`, `dev_builds.rs` | fenêtres Réglages, Export, Mise à jour, Builds de dev |
| `general.rs` | textes communs à plusieurs zones, menus, raccourcis, dialogues |

Une nouvelle zone peut avoir sa table : un fichier de plus dans `src/i18n/en/`, ajouté à `TABLES` dans
`src/i18n/en/mod.rs`. Deux tests vérifient les tables : une même clé n'est pas dans deux tables, et chaque `tr("…")` écrit dans le
code a sa traduction (un texte français retouché sans retoucher sa clé fait échouer `cargo test`). Les textes
passés à `tr` par une variable (tableaux `MODES`, `STATUSES`…) ne sont pas vérifiés.

## Données utilisateur

Tout ce que CheckMate mémorise est dans `%APPDATA%\CheckMate\` (`~/.local/share/CheckMate` hors Windows) :
`settings.json`, `annotations\`, `pipelines\`, `checkmate.log`, `crash.log`. Le jeton GitHub des versions 0.5.2 et
0.5.3 (Gestionnaire d'identification de Windows, « CheckMate/github » ; hors Windows : fichier `github_token`) est
effacé au lancement par `updater::forget_legacy_token`. Le format des annotations est celui
de CheckMate 0.1 : ne le cassez pas sans migration.

## Captures d'écran de la documentation

Les captures de `README.md` et de `docs/utilisation.md` sont dans `docs/images/`, en français, fenêtre de
1600 × 950, sur un projet de démonstration (images de synthèse, profil par défaut, jamais de médias de projet réels)
créé par `tools/demo_project.py` (Python 3 avec numpy et Pillow) :

```bash
python3 tools/demo_project.py /projets/PUB_DEMO
```

Les captures se refont sous Linux sans écran : serveur X virtuel (`Xvfb :99 -screen 0 1600x950x24`), rendu logiciel
(Mesa llvmpipe), `CHECKMATE_NOVSYNC=1` (sans quoi l'image ne se rafraîchit pas sous Xvfb), un `HOME` vide pour
partir des réglages par défaut, puis `xdotool` pour cliquer et `import -window root` pour capturer. Compressez
ensuite avec `pngquant`. Refaites celles qui changent quand l'interface évolue.

## Couleur

`assets/ocio_bake.bin` contient la config OCIO ACES studio (ACES 2.0) précalculée (PyOpenColorIO 2.6), plus la
view « ACES 1.0 - SDR Video » prise dans la studio-config ACES 1.3 et une view « sRGB » directe (courbe écran sur
les valeurs linéaires d'entrée). Ne modifiez pas ce fichier à la main : régénérez-le avec

```bash
pip install opencolorio numpy
python tools/bake_ocio.py assets/ocio_bake.bin
```

Le script affiche l'écart avec OCIO pour chaque combinaison entrée / écran / view (en niveaux sur 255).
