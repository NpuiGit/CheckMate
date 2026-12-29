# Releasing a version

Npui and Paul only. An AI agent may run these steps **only under the direct control of one of them**: they
follow the session live and explicitly ask for the release, with the version number. An autonomous agent
(scheduled, triggered by a comment or by another agent) doesn't change the version, doesn't tag and doesn't run
the Release. Full conditions: [AGENTS.md](../AGENTS.md#merge-and-release-only-under-direct-control).

## Numbering

`0.MINOR.PATCH` (e.g. `0.4.10`):

- **PATCH**: fixes and small improvements;
- **MINOR**: a notable set of features or a behavior change (e.g. 0.3 → 0.4: video export);
- `1.0.0` will mark a version considered complete and stable.

**Pre-release**: `X.Y.Z-beta.N` (then `-rc.N` if needed), same steps with that number in `Cargo.toml` and the
tag `vX.Y.Z-beta.N`. The Release is published as a *pre-release*, never "Latest": CheckMate only offers it to
users who ticked "Also offer pre-releases". The CHANGELOG section is optional for a pre-release (without it, the
notes just say "Version X.Y.Z-beta.N").

## Steps

1. On a `chore/version-X.Y.Z` branch:
   - `version = "X.Y.Z"` in `Cargo.toml` (then `cargo build` to update `Cargo.lock`);
   - in `CHANGELOG.md`, rename `## [Unreleased]` to `## [X.Y.Z]` and open a new empty `## [Unreleased]`
     section above it.
2. PR to `main`, CI green, merge.
3. Tag on `main`:

   ```bash
   git switch main && git pull
   ```

   ```bash
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

   or: **Actions > Release > Run workflow**, branch `main`, tag `vX.Y.Z` (the tag is created on publish).
   `v*` tags are protected: once published, only the maintainer (Npui, admin) can move or delete one
   (see [ci-cd.md](ci-cd.md#main-and-tag-protection)).

The `.github/workflows/release.yml` workflow:

- checks that the commit is on `main` and that the `Cargo.toml` version matches the tag;
- builds `CheckMate.exe` for Windows (`x86_64-pc-windows-gnu`, embedded icon) with the Rust version of the CI and the
  exact dependencies of `Cargo.lock` (`--locked`);
- downloads ffmpeg (**GPL shared** build with libx264 from
  [FFmpeg-Builds](https://github.com/FFmpeg-Builds/FFmpeg-Builds), formerly BtbN/FFmpeg-Builds), always the same
  build until it is bumped (below), and stops if its SHA-256 is not the expected one;
- assembles the installer with `packaging/assemble.sh` (NSIS) and publishes the `CheckMate X.Y.Z` Release, with
  the `## [X.Y.Z]` section of `CHANGELOG.md` as notes. Re-run on an existing tag, it replaces the installer and
  the notes. A tag with a suffix (`vX.Y.Z-beta.N`) is published as a *pre-release*.

CheckMate reads these Releases for its updates (`src/updater.rs`): the Release must keep a `*_Setup.exe` file;
the SHA-256 digest given by GitHub is checked after download.

GitHub attaches each version's sources to the Release automatically ("Source code").

## Bumping ffmpeg

The build is pinned at the top of `release.yml`: `FFMPEG_TAG`, `FFMPEG_ZIP` and `FFMPEG_SHA256`. Take the **last
autobuild of a month** (`autobuild-YYYY-MM-<last day>-…`): FFmpeg-Builds keeps those for two years and deletes the
other days' after two weeks. The current one, from 2026-11-30, must be replaced before the end of November 2028.

1. In that [release](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases), take the name of the
   `ffmpeg-N-…-win64-gpl-shared.zip` file and its line in `checksums.sha256`.
2. Change the three values in a `chore/` PR.
3. On Windows, with this ffmpeg in the `ffmpeg\` folder of an installation: open a movie, export H.264 and ProRes.

## The installer

`CheckMate_vX.Y.Z_Setup.exe`, the Release's only file. Script: `packaging/installer/checkmate.nsi`.

- **Per-user** install, no admin rights: `%LOCALAPPDATA%\Programs\CheckMate` by default, listed in "Installed
  apps" (key `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\CheckMate`).
- Components: **Start menu** shortcut (ticked by default), **Desktop** (unticked) and **Open with CheckMate** in
  Explorer's right-click menu (ticked). On update, existing shortcuts are kept, and unticked ones are removed;
  the right-click menu choice is remembered (`HKCU\Software\CheckMate\ShellMenu`).
- Right-click menu: per-user verbs `HKCU\Software\Classes\<type>\shell\CheckMate` for `Directory`,
  `Directory\Background` and `SystemFileAssociations\.<ext>` (media extensions, list in the script), plus
  `CheckMate.A` / `CheckMate.B` ("Open as A / B in CheckMate", `--a` / `--b`) on media files; they don't
  change the files' default program. Uninstall removes only these keys. Settings > General > Explorer writes the
  same keys (`src/shell_menu.rs`, same extension list) and the same `ShellMenu` value.
- `.mov` / `.mp4` association: not an installer component. Settings > General > Explorer registers CheckMate as a
  candidate (`src/file_assoc.rs`: ProgID `HKCU\Software\Classes\CheckMate.Video`, the extensions'
  `OpenWithProgids`, `Software\CheckMate\Capabilities` and `Software\RegisteredApplications\CheckMate`); the user
  confirms the default in Windows. Uninstall removes these keys (the `Capabilities` key goes with
  `Software\CheckMate`).
- Update over an existing install: the installer waits for CheckMate to close, empties `ffmpeg\`, `docs\` and
  `examples\`, then copies everything again.
- Uninstall: removes the installed files and shortcuts; never `%APPDATA%\CheckMate` (user data).
- Language: French if Windows is in French, English otherwise.
- Command line: `/S` (silent), `/DESKTOP`, `/NOSTARTMENU`, `/NOCONTEXTMENU`, `/RELAUNCH` (restarts CheckMate at the end),
  `/D=path` (last). In silent mode, it waits up to 30 s for CheckMate to close. Updating from the app runs it
  with `/S /RELAUNCH /D=<exe folder>`.
- Unsigned: SmartScreen warns on first run (see the README).

| Installed in the folder | Source |
|---|---|
| `CheckMate.exe` | `cargo build --release --target x86_64-pc-windows-gnu` |
| `README.md`, `README.fr.md`, `CHANGELOG.md`, `docs\usage.md`, `docs\usage.fr.md` | repository |
| `LICENSE.txt` | `LICENSE` (CheckMate's GPL-3.0-or-later) |
| `third-party-licenses.txt` | `packaging/third-party-licenses.txt` |
| `examples\` | `packaging/examples/` (example project template `example_other_studio.json`) |
| `ffmpeg\` | ffmpeg.exe, ffprobe.exe and their DLLs, `LICENSE.txt` (not versioned here: heavy binaries) |
| `Uninstall.exe` | created by the installer |

To build the installer locally (Linux, `nsis` and `mingw-w64` packages):

```bash
WINDRES=x86_64-w64-mingw32-windres cargo build --release --target x86_64-pc-windows-gnu
```

```bash
packaging/assemble.sh X.Y.Z target/x86_64-pc-windows-gnu/release/checkmate.exe path/to/ffmpeg/bin
```
