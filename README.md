<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/checkmate_light.png">
    <img src="assets/checkmate.png" width="128" alt="CheckMate icon">
  </picture>
</p>

<h1 align="center">CheckMate</h1>

<p align="center">
  <a href="https://github.com/NpuiGit/CheckMate/actions/workflows/ci.yml"><img src="https://github.com/NpuiGit/CheckMate/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/NpuiGit/CheckMate/releases/latest"><img src="https://img.shields.io/github/v/release/NpuiGit/CheckMate" alt="Release"></a>
</p>

<p align="center"><b>English</b> | <a href="README.fr.md">Français</a></p>

A review player for each department's output (animation, compositing, edit cut, flame, fx, lab, lighting,
motion, paint, roto, AI) on a CG / commercial project: fast playback of EXR, JPG, PNG, TIFF, WebP sequences and QuickTimes, A / B
comparison, ACES 2.0 color on the GPU, annotations and video export.

A Windows (64-bit) program, `CheckMate.exe`, written in Rust (egui + wgpu). The interface is available in
English and French.

![CheckMate: two compositing versions compared in split mode, missing frames flagged in the timeline](docs/images/compare-split.png)

## Install and run

1. Download `CheckMate_vX.Y.Z_Setup.exe` from the
   [latest Release](https://github.com/NpuiGit/CheckMate/releases/latest).
2. Run it: it installs for you only, **without admin rights**, in `%LOCALAPPDATA%\Programs\CheckMate`.
   Tick the shortcuts you want (Start menu, Desktop) and **Open with CheckMate** in Explorer's right-click menu.
3. Start CheckMate from the Start menu, the Desktop or the installer's last page.

The installer is not signed: Windows SmartScreen may show "Windows protected your PC"; click **More info**, then
**Run anyway**.

- **Update**: run the new version's installer over the old one (close CheckMate first; the shortcuts and right-click
  menu chosen last time are kept).
- **Uninstall**: Settings > Apps > Installed apps > CheckMate.
- Settings, annotations, projects and templates (`%APPDATA%\CheckMate\`) are kept in both cases.
- **Deploying to several machines**: `CheckMate_vX.Y.Z_Setup.exe /S` installs silently (add `/DESKTOP` for a
  Desktop shortcut, `/NOSTARTMENU` to skip the Start menu, `/NOCONTEXTMENU` to skip the right-click menu,
  `/D=C:\path` last for another folder);
  `Uninstall.exe /S` in the install folder uninstalls.

The `ffmpeg\` folder installed next to `CheckMate.exe` is used to read QuickTime / MP4 and for video export.

After a crash, details are written to `%APPDATA%\CheckMate\crash.log` and errors to
`%APPDATA%\CheckMate\checkmate.log`: attach them to your report.

## At a glance

- **Project browser**: shots, departments, versions, status badges (missing frames, different range…).
- **A / B comparison**: A, B, side by side, rotatable split, difference, matte overlay.
- **Assemble**: play the shots one after the other with their cuts and handles, on a small editing timeline.
- **Color**: built-in OpenColorIO, ACES studio config (ACES 2.0) by default or the studio's own OCIO config (.ocio
  file, OCIO variable, file rules); applied on the GPU, HDR videos (PQ, HLG) recognized.
- **Annotations** as review notes (comment, drawings, frame range, reference images), PDF review export.
- **Video export**: MP4 H.264, ProRes 422 HQ / 4444, with comparison, burn-ins and sound.
- **Projects**: switch between projects and their sub-folders (shots, assets…), bookmarks; describe a studio's folder
  tree and naming without touching the code, reuse it with templates.

| Annotations and review notes | Roto overlaid on the plate |
|---|---|
| ![Annotations: ellipse, arrow and text on the frame, version note](docs/images/annotations.png) | ![Roto loaded in A, plate put in B automatically, colored matte and outline](docs/images/roto-overlay.png) |
| **Color correction** | **Video export** |
| ![Color correction window: saturation, contrast, gamma, gain, offset, tint](docs/images/color-correction.png) | ![Video export window: source, size, format, burn-ins, sound](docs/images/export-video.png) |

More screenshots in the [user guide](docs/usage.md) (screenshots show the French interface).

## Documentation

| Document | Contents |
|---|---|
| [docs/usage.md](docs/usage.md) ([FR](docs/usage.fr.md)) | User guide: features, shortcuts, projects and templates |
| [CHANGELOG.md](CHANGELOG.md) | What's new in each version |
| [docs/development.md](docs/development.md) | Building, code architecture, translations, tests |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Proposing a change (branches, PRs, review) |
| [docs/branches.md](docs/branches.md) | Branch layout and rules |
| [docs/ci-cd.md](docs/ci-cd.md) | Continuous integration, Release, `main` protection |
| [docs/releasing.md](docs/releasing.md) | Publishing a version |
| [AGENTS.md](AGENTS.md) | Rules for AI agents (Claude Code, Codex…) |

## License

CheckMate is free software: you can redistribute it and/or modify it under the terms of the
[GNU General Public License](LICENSE), version 3 or (at your option) any later version. It comes with
no warranty.

## Third-party licenses

The `ffmpeg\` folder shipped by the installer is a GPL build from [FFmpeg-Builds](https://github.com/FFmpeg-Builds/FFmpeg-Builds)
(with x264); its license is in `ffmpeg\LICENSE.txt`.

OpenColorIO and its dependencies (yaml-cpp, Expat, Imath, pystring, zlib, minizip-ng) are built into
`CheckMate.exe`, as are the interface icons, from [Phosphor](https://phosphoricons.com) (MIT); their licenses are in
`third-party-licenses.txt`.
