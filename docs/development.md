# Development

## Prerequisites

- Stable Rust (`rustup`), edition 2021.
- `cmake`, `git`, a C++17 compiler and network access on the first build: `build.rs` downloads and builds
  OpenColorIO (see [Color](#color)).
- To build the Windows exe from Linux: `rustup target add x86_64-pc-windows-gnu` and the packages
  `gcc-mingw-w64-x86-64`, `g++-mingw-w64-x86-64` and `binutils-mingw-w64-x86-64` (or any `mingw-w64`).
- To run from source: `ffmpeg` and `ffprobe` in the `PATH` (or in an `ffmpeg/` folder next to the executable)
  for QuickTimes and video export.

## Build and test

```bash
cargo build --release                       # dev machine (Linux or Windows)
cargo test                                  # unit tests (color, scan, pipeline, YUV conversion)
cargo run --release                         # run CheckMate
./target/release/checkmate --perf run       # headless benchmarks (see performance.md)
```

Windows exe from Linux (what CI and Release do):

```bash
WINDRES=x86_64-w64-mingw32-windres cargo build --release --target x86_64-pc-windows-gnu
```

`WINDRES` embeds the `assets/checkmate.ico` and `checkmate_light.ico` icons; the MinGW linker is set in `.cargo/config.toml`.
`build.rs` also raises the main thread's stack to 16 MB on Windows.

Code quality (blocking in CI, see [ci-cd.md](ci-cd.md)):

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Style is set by `rustfmt.toml` (120-column lines) and all code complies: run `cargo fmt` before committing.

## Repository layout

```
src/              Rust code (one module per topic, see below)
assets/           icons, logo, embedded in the exe
packaging/        Windows installer (NSIS), assembly script, example project template
docs/             documentation (screenshots in docs/images/)
tools/            helper scripts (demo project for screenshots)
.github/          CI, Release, PR template, Dependabot, CODEOWNERS
native/           C++ interface to OpenColorIO (ocio_shim.cpp)
build.rs          Windows resources (icon, stack), builds OpenColorIO and native/
```

## Code architecture

| Module | Role |
|---|---|
| `main.rs` | entry point, eframe / wgpu window, log and crash capture |
| `app_icon.rs` | icon of the main window, light or dark like Windows |
| `app/` | application state and logic, one topic per file (see below) |
| `ui/` | interface, one area per file (see below) |
| `settings.rs`, `settings_ui.rs` | persisted settings (`settings.json`) and Settings window |
| `userfile.rs` | JSON files of the user folder shared by every open window: lock, atomic write, three-way merge on save, damaged file set aside |
| `attachments.rs` | reference images of the notes: import (file picker, dropped files), shrink, store by hash in `annotations\attachments\` |
| `pdf.rs` | minimal PDF writer for the review export (Helvetica text, JPEG / Flate images); pages also list what they draw, for the preview |
| `cursor.rs` | annotation cursor: on Windows a system cursor (window subclassed for `WM_SETCURSOR`), so it never lags; drawn by the viewer elsewhere |
| `scanner.rs` | reads the project tree and detects sequences (in the background); free sub-folders (`scan_tree`): a date is a `Shot` with one department without a name, `Version::group` is the folder |
| `pipeline.rs` | pipeline settings of a sub-folder (folder tree, departments, naming); `current()`: the one shown in the browser, `of(path)`: the one a media is in (A and B can come from another project) |
| `projects/` | projects and their file (`projects.json`), templates (`templates.rs`), first project from the former settings (`migrate.rs`) |
| `project_settings_ui.rs` | Settings > Projects tab |
| `readers.rs` | EXR / JPG / PNG / TIFF decoding and metadata |
| `cryptomatte.rs` | Cryptomatte layers (`#Crypto:<name>` AOVs): detection and manifest from the EXR metadata (ranks in one part or spread over parts, one per layer as V-Ray writes them), false-color ID view decoded as a `baked` 8-bit frame (with a selection `Look`: highlight / isolate / matte, part of the cache `Variant` key), compact per-pixel ID map for the color picker |
| `edit.rs` | the edit of Assemble, without interface nor media: shots with their place, cut, slip, speed, scale; what plays at each frame (`Part`), trim, roll, insertion |
| `movie.rs`, `audio.rs` | QuickTime / MP4 via ffprobe / ffmpeg; sound via cpal, on the default device: a thread opens the stream again when that device changes (`keep_output`) |
| `timecode.rs` | SMPTE timecode: reading, counting in frames, drop-frame |
| `cache.rs` | in-memory cache of decoded frames, decoding threads, memory budget; an image whose file can't be read stays in error and is read again later (`Retries`, `App::retry_reads`); loads in the playback direction (movies backward: short parts, each decoded forward, `reverse_parts`); A and B on the same media share one `ClipShared` (same `uid`), hence the same images |
| `color.rs`, `color_ocio.rs`, `ocio.rs` | OCIO / ACES color: config choice (Settings), input detection, conversions sampled from OpenColorIO (`native/ocio_shim.cpp`) into curves / 3D LUTs; the config is analysed on its own thread while the window opens (`color::init`), `config()` waits for it |
| `scopes.rs` | scopes window (parade, waveform, vectorscope, histogram) from the sampled displayed image; CPU computation used as fallback and as the reference of the GPU maths |
| `scopes_gpu.rs`, `scopes.wgsl` | scopes computed on the GPU (compute shaders appended to `viewer.wgsl` to reuse its colour conversion), drawn as egui textures |
| `gpu.rs`, `viewer.wgsl`, `unpack.rs` | GPU viewer rendering, YUV / RGB conversions, zebras; color correction in the shader (`grade`), same math on the CPU in `color::Grade` (copy, export); levels and curves after the view (`tone`, curves table in `Params.crv` so the per-pixel `Slot` copy stays small) |
| `tone.rs` | levels and curves on the displayed values (`Tone`, carried in `Grade::tone`): CPU math, twin of `tone()` in `viewer.wgsl` |
| `timeline.rs` | timeline: cache, missing frames, note bars (lanes, hover, click, edge drag to change the range), shot-change notches (snapping, drag, add, delete) |
| `scenes.rs` | scene detection: ffmpeg scene score of each image of a movie (separate low-priority process, scaled down, background thread), cuts picked from the score peaks |
| `annotations.rs` | review notes (text + drawings over a frame range), general note, shot-change notches (`cuts`), file format and migration |
| `render.rs` | CPU rendering of the view (A / B modes, overlay) in 8 or 16 bits, row by row, with the color tables of `color::Baker`; a smaller output averages the pixels it covers; annotations and frame number drawn on the image: copy, review export, video export |
| `export_ui.rs` | video export: window, then reading, rendering and ffmpeg encoding at the same time (`encode`), on threads of its own |
| `export_ui/edit.rs` | export of an Assemble edit: `Plan` (the edit as it is when the export starts), its shots read one after the other (`Reader`, movies forward or backward), its burn-ins, and the settings and preview that only it has |
| `dragout.rs` | dragging a media file to Windows Explorer |
| `shell_menu.rs` | "Open with CheckMate" (and "Open as A / B" on media files) in Explorer's right-click menu: per-user registry verbs, same keys as the installer component (Settings > General) |
| `instance.rs` | one window per installed exe: a launch with paths while CheckMate runs hands them to the open window (lock file + loopback socket with a token in the user folder) |
| `updater.rs`, `updater_ui.rs` | updates: GitHub Releases (ureq, system TLS, no token), download, installer; window and settings |
| `dev_builds.rs`, `dev_builds_ui.rs` | Dev builds of main and PRs: `dev-builds` GitHub pre-release, download, side-by-side launch; Help > Dev builds window |
| `icons.rs` | interface icons: [Phosphor](https://phosphoricons.com) (`assets/phosphor/`, MIT, only the ones used; play is mirrored for reverse) plus three of our own (zebra, crop mask, TC), rasterized with tiny-skia once per on-screen size. To add one: copy its SVG there and add its name to the `phosphor!` list |
| `perf/` | headless benchmarks `checkmate --perf`: synthetic media, scenarios, comparison of two builds (see [performance.md](performance.md)) |
| `i18n/` | interface language (`tr`, `tf!`); English translations in `i18n/en/`, one table per area |

Data modules (`scanner`, `pipeline`, `readers`, `cryptomatte`, `movie`, `cache`, `color`, `annotations`, `render`) depend on
neither egui nor `App`: they get what they need as parameters (e.g. a `Snap` for `render`, a wake-up function for
the cache). Keep them that way: it lets them be tested alone and, later, moved into a library.

### Application state (`src/app/`)

`App` (in `app/mod.rs`) holds the shared state: settings, cache, annotations, `a` / `b` clips, background task
channel (`poll_background`), open windows. The rest is grouped by topic, in an `App` field whose struct is
defined alongside the `App` methods that handle it:

| File | `App` field | Contents |
|---|---|---|
| `browser.rs` | `browser: BrowserState` | project and sub-folder shown, their scan, shots, expanded tree, selection, filters, validation |
| `bookmarks.rs` | (in `projects` and `browser`) | bookmarks: what they point to, background scan of their shots, jump in the tree |
| `media_bookmarks.rs` | (in `projects` and `browser`) | bookmarks on media outside the project's tree (`Project::media`, paths): dropped media, background search and check |
| `drag_out.rs` | `dragout: DragOutState` | dragging a version to Explorer |
| `launch.rs` | `launch: LaunchQueue` | paths given on the command line (Explorer's "Open with CheckMate", `--a` / `--b`) or received from later launches, gathered for 400 ms (one process per selected file) and opened like a drop |
| `media.rs` | — | background sequence preparation, loading a version, pending opens |
| `meta.rs` | `meta: MediaInfo` | info and metadata windows |
| `playback.rs` | `play: Playback` | current frame, range, in / out, frame rate, speed, direction, timecode, timeline; fast moves of the playhead (`rush`, `settle`): movies show keyframes (`FrameCache::peek`, `view.approx`), their caching starts again at rest |
| `assemble.rs` | `asm: Assemble` | Assemble workspace: the edit, its media prepared in the background, undo, drags, file. The clip under the playhead is `a`; Compare's clips are set aside (`Parked`). `asm_request` gives the cache the parts to load (`FrameCache::request_spans`), from the playhead on; `playback.rs` counts in positions of the edit (`pos`, `lo`, `hi`) |
| `assemble_notes.rs` | in `asm` | Notes of the edit, in its frames: those of the version of each shot, and those over several shots, in an annotation file named after the edit's; the ends of these follow their images (`edit::Anchor`) |
| `assemble_export.rs` | — | the edit described for its export (`asm_plan`), most frequent size of its shots, shots that can't be read |
| `compare.rs` | `cmp: Compare` | B choice, A / B modes, wipe, overlay, difference |
| `view.rs` | `view: ViewState` | zoom, pan, channels, HUD, zebras, slot size, pixel aspect ratio |
| `colors.rs` | `cc: ColorCorrection` | input space, view, display, AOV, 8-bit cache, color correction |
| `color_tools.rs` | (in `cc.tools`) | Levels and Curves state, their `Tone`, histograms of the displayed image, Auto, settings `cc/levels`, `cc/curves` |
| `sound.rs` | `audio: AudioState` | sound tracks, source, volume |
| `annot.rs` | `annot: AnnotTools`, `notes: NotesState` | annotation tools, shapes, notes, selection |
| `note_images.rs` | (in `notes.images`) | reference images: background import and texture loading, enlarged view |
| `probe.rs` | `probe: Probe` | color picker and loupe |
| `outliner.rs` | `outliner: Outliner` | Cryptomatte outliner and selection: listed layer, filter, sorted manifest names, IDs under the picker, selected IDs per layer and display mode, synced into each clip's cache variant (`ClipState::crypto_look`) |
| `capture.rs` | — | work done away from the interface thread: `Capture` describes a frame of the player there (view, images to read, drawings) and is rendered by a `Task` (progress, cancelled when dropped) |
| `review.rs` | — | current view described for `render` (`snap`), A / B images, view copy, review export (`ReviewPlan`, then the PDF built in memory by a `Task`; `ReviewExport` settings) |
| `review_preview.rs` | (in `notes.preview`) | review PDF preview before export (window in `ui/review_preview.rs`) |
| `session.rs` | `layout: Layout` | panels, widths, full screen; saved and restored session |
| `diagnostic.rs` | — | speed diagnostic |
| `scenes.rs` | `scenes: Scenes` | scene detection: movie analysed (A, else B), its notches, analysis job, edits from the timeline, saved with its notes |
| `hotkeys.rs` | `hotkeys: Hotkeys` | hotkey manager: gathers the actions the topics declare, dispatches keys, shortcut texts |
| `slot_bar.rs` | — (in `settings.json`) | menus shown in the A / B headers (`SlotMenu`); hiding one returns it to automatic (pixel ratio, input, view) |

As in `ui/`, each file starts with `use super::*;`; internal methods are `pub(super)`.

### Keyboard shortcuts

Shortcuts are not written in the UI code. Each action declares itself in the file of its topic: an `Action` const
(`HK_…`) with a stable id (`topic.name`), a help-window group, a French label, its default shortcuts and its
handler (`fn(&mut App, &egui::Context)`), listed in that module's `ACTIONS`:

```rust
pub const HK_UNDO: Action =
    Action::new("annot.undo", Group::Annotations, "Annuler la dernière annotation", &[ctrl(Key::Z)], |app, _| {
        app.undo_shape()
    });
pub(super) const ACTIONS: &[Action] = &[/* …, */ HK_UNDO];
```

`Hotkeys` (`app/hotkeys.rs`, `app.hotkeys`) gathers the lists of `DECLARED` (a module that declares actions for
the first time is added there). `ui/shortcuts.rs` asks it each frame for the actions pressed and runs them; the
most specific shortcuts are tried first (Ctrl+Shift+C before Ctrl+C, Shift+→ before →). Actions are listened to
in the viewer only (no text field focused, no settings window or text prompt), unless declared `.always()`.

Tooltips, menus and the help window never spell a key: they ask the manager, `app.hotkeys.tip(label, &HK_UNDO)`
(`label (Ctrl+Z)`) or `app.hotkeys.text(&HK_UNDO)` (`Ctrl+Z`); the help window lists every declared action by
group. Labels go in `src/i18n/en/hotkeys.rs`. Tests check that ids are unique, that no two actions share a
shortcut and that every label is translated.

### Adding a feature

A new feature preferably goes in its own files rather than existing ones:

- its state in its own struct, added as an `App` field (like `updater` or `probe`), with its methods in
  `src/app/<topic>.rs`, or in a separate module like `updater.rs` if it barely depends on the rest;
- its interface in `src/ui/<topic>.rs` (or a `<topic>_ui.rs` for a separate window), called from `ui::draw` or
  the toolbar;
- its translations in its area's table under `src/i18n/en/`, or in a table of its own.

That way a PR mostly touches its own files, and two open branches get in each other's way less.

### Interface (`src/ui/`)

`ui/mod.rs` holds the overall layout (`draw`) and shared constants (`SEP`…). Each interface area has its
own file:

| File | Area |
|---|---|
| `theme.rs` | look of the interface: neutral greys, meaning of the colors, sizes, and the shared widgets (buttons, lists, sliders, number fields, menus, tooltips, `?` help). New interface code takes its colors and widgets from here |
| `browser.rs` | browser: shot / department / version tree, filters, details |
| `drag_out.rs` | dragging a version to Explorer, media choice |
| `drop.rs` | files dropped on the window |
| `menus.rs` | menu bar, folder and file pickers |
| `shortcuts.rs` | keyboard shortcuts: runs the actions the hotkey manager reports pressed |
| `header.rs` | A / B header (slot blocks) |
| `slot_bar.rs` | Settings > Slot A-B tab: header menus shown, Cryptomatte |
| `compare.rs` | windows under the mode buttons (alignment of B, settings of the mode); full screen button and channels list, shown with the tools |
| `assemble.rs`, `assemble_timeline.rs`, `assemble_notes.rs`, `assemble_window.rs` | Assemble: workspace menu, shot bar, shots dragged from the browser; timeline (tools, blocks, handles, magnet); bars of the notes; shot settings window |
| `transport.rs` | playback bar, sound, status text |
| `scenes.rs` | scene detection button (state, progress, right-click menu) |
| `toolbar.rs`, `annot_bar.rs` | right-hand toolbar and its menus; its annotation block |
| `overlays.rs` | info and metadata windows |
| `color_tools.rs` | CC button (click on / off, right-click menu) and the Correction, Levels and Curves windows |
| `os_window.rs` | floating windows and dialogs (`OsWindow`, `OsWindow::dialog`) as system windows (egui viewports): CheckMate title bar, system move/resize, owned by the main window on Windows; `CHECKMATE_INNER_WINDOWS` keeps them inside; `OsWindow::over` (shot settings of Assemble) is always inside, and slides out from under a point |
| `viewer.rs` | viewer: zoom, pan, wipe, annotation drawing |
| `viewer_menu.rs` | right-click menu of the viewer (zoom; bookmark, folder and path of the media under the mouse) |
| `hud.rs`, `loupe.rs` | HUD and PAR menu; color picker loupe |
| `notes.rs` | notes panel (general note, Preview/Export PDF, one card per note with editable frames) |
| `outliner.rs` | Cryptomatte outliner window |
| `review_preview.rs` | review PDF preview window |
| `dialogs.rs` | dialogs, toast, floating windows (`show_win`) |

Each submodule starts with `use super::*;` and so sees the imports and constants of `ui/mod.rs`; its functions
are `pub(super)` (visible throughout `ui`), or `pub` if another module of the application uses them.
A new interface area goes in a new file rather than at the end of an existing one.

Comments and commit messages are in English.

## Interface text

Interface strings are written **in French** directly in the code. Each new string must have its English
translation in `src/i18n/en/` (the key is the exact French text). `tr("…")` returns the translation, `tf!`
picks between two `format!` templates.

Translations are grouped by area, so two PRs don't add their lines in the same place:

| Table | Area |
|---|---|
| `browser.rs` | browser, drag to Explorer |
| `header.rs` | A / B header, comparison, color (input, view, display, AOV) |
| `playback.rs` | playback bar, sound, timeline |
| `assemble.rs` | Assemble workspace |
| `viewer.rs` | viewer, HUD, color picker, loupe |
| `toolbar.rs` | right-hand toolbar, info / metadata / color correction windows, annotations, notes |
| `settings.rs`, `export.rs`, `updater.rs`, `dev_builds.rs` | Settings, Export, Update, Dev builds windows |
| `hotkeys.rs` | shortcut action labels, help-window groups, key names |
| `general.rs` | strings shared by several areas, menus, shortcuts, dialogs |

A new area can have its own table: one more file in `src/i18n/en/`, added to `TABLES` in `src/i18n/en/mod.rs`.
Two tests check the tables: no key is in two tables, and every `tr("…")` written in the code has its
translation (a French string edited without editing its key makes `cargo test` fail). Strings passed to `tr`
through a variable (`MODES` array…) are not checked.

## User data

Everything CheckMate stores is in `%APPDATA%\CheckMate\` (`~/.local/share/CheckMate` outside Windows):
`settings.json`, `projects.json`, `annotations\`, `pipelines\` (templates), `checkmate.log`, `crash.log`. The GitHub token of versions 0.5.2
and 0.5.3 (Windows Credential Manager, "CheckMate/github"; outside Windows: `github_token` file) is erased at
launch by `updater::forget_legacy_token`. The annotation files are in
format 2 (notes over frame ranges, since 0.7.0); those of CheckMate 0.1 to 0.6 are converted when opened, the old
file kept as `.v1.json.bak`. Don't break the format without a migration.

Several windows can write these files. Save through `userfile.rs`: read the file again under its `write.lock`, `merge` the
changes made since this window last read or wrote it, then write. A new list whose items should be merged one by one goes
in `userfile::LISTS`, or gives its items an `id`.

## Documentation screenshots

Screenshots for `README.md` and `docs/usage.md` are in `docs/images/`, taken in the English interface, window
1600 × 950, on a demo project (synthetic images, default template, never real project media) created by
`tools/demo_project.py` (Python 3 with numpy and Pillow):

```bash
python3 tools/demo_project.py /projects/PUB_DEMO
```

Screenshots can be redone on Linux without a display: virtual X server (`Xvfb :99 -screen 0 1600x950x24`),
software rendering (Mesa llvmpipe), `CHECKMATE_NOVSYNC=1` (otherwise the image doesn't refresh under Xvfb), an
empty `HOME` to start from default settings, then `xdotool` to click and `import -window root` to capture.
Then compress with `pngquant`. Redo the ones that change when the interface evolves.

## Documentation languages

English is the default. The user-facing docs also exist in French: `README.fr.md` and `docs/usage.fr.md`.
A PR that changes `README.md` or `docs/usage.md` updates the French file in the same PR (and vice versa).
The other docs are English only.

## Color

Every config, the built-in one (`ocio://studio-config-latest`) as well as an external one (Settings > General >
Color config), is read by **OpenColorIO 2.6**, statically linked. `build.rs` clones OCIO's tag, applies two
MinGW patches, builds it with CMake (dependencies downloaded by OCIO: yaml-cpp, expat, Imath, pystring, zlib,
minizip-ng) once per target into `target/ocio/<target>/` (about 2 minutes, shared by all profiles), then builds
`native/ocio_shim.cpp` (small C interface called by `src/ocio.rs`). Useful variables: `CHECKMATE_OCIO_CACHE`
(folder for these builds, used by CI), `CHECKMATE_OCIO_DIR` (already built OCIO install), `CHECKMATE_OCIO_SRC`
(already downloaded sources). To change version or options, edit `VERSION` / `REV` in `build.rs`.

Under clippy (`RUSTC_WORKSPACE_WRAPPER` contains `clippy-driver`), `build.rs` doesn't build OpenColorIO: clippy
doesn't link, so CI checks the Windows code with only the MinGW C compiler (for mimalloc), not the C++ one.

OCIO doesn't run while displaying: `color_ocio.rs` reduces each input to "1D curve then matrix" to the
`scene_linear` role (otherwise a full 3D LUT per view), each view to "matrix then display curve" (shader mode 1,
exact) or to a 65³ 3D LUT indexed in ACEScct (mode 3). A non-separable input (HLG, ACEScc, ADX, 3D LUT) has a full
LUT per view, shaped by its neutral response. Each slot's `m_ref` matrix gives the linear reference value; the zebras
don't use it: they compare the file values with the input's bounds (`Backend::zebra_bounds`). View LUTs are built in the background at startup (`warm_up`, after
the analysis), the others on first use; OCIO's processor cache is cleared afterwards.

The built-in config adds two views, as Nuke users expect: "ACES 1.0 - SDR Video" on SDR displays, taken from
OCIO's ACES 1.3 studio config (`ocio://studio-config-v2.2.0_aces-v1.3_ocio-v2.4`, same ACES2065-1 reference and
XYZ D65 display space), and a direct "sRGB" view on the sRGB display (sRGB curve on the linear input values, no
primaries change, like nuke-default's sRGB view).

The tests in `color_ocio.rs` compare the result with OCIO applied pixel by pixel on OCIO's ACES studio config;
`perf_audit` (ignored; run `cargo test --release perf_audit -- --ignored --nocapture`) measures analysis time,
LUTs and memory.
