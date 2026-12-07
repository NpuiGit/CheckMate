# CheckMate

[![CI](https://github.com/NpuiGit/CheckMate/actions/workflows/ci.yml/badge.svg)](https://github.com/NpuiGit/CheckMate/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/NpuiGit/CheckMate)](https://github.com/NpuiGit/CheckMate/releases/latest)

Lecteur de vérification des sorties par département (animation, compositing, fx, labo, lighting, motion,
paint, roto, ia) d'un projet CG / pub : lecture rapide des séquences EXR, JPG, PNG, TIFF et des QuickTime,
comparaison A / B, couleur ACES 2.0 sur la carte graphique, annotations et export vidéo.

Un seul programme Windows, `CheckMate.exe`, écrit en Rust (egui + wgpu), sans installation.

## Installer et lancer

1. Téléchargez `CheckMate_vX.Y.Z.zip` depuis la [dernière Release](https://github.com/NpuiGit/CheckMate/releases/latest).
2. Dézippez-le où vous voulez, ou par-dessus l'installation existante : le dossier racine s'appelle toujours `CheckMate`.
3. Double-cliquez **CheckMate.exe** (ou **CheckMate.bat**, qui recrée aussi le raccourci `CheckMate.lnk` avec l'icône).

Gardez le dossier `ffmpeg\` à côté de `CheckMate.exe` : il sert à lire les QuickTime / MP4 et à l'export vidéo.

En cas de plantage, le détail est écrit dans `%APPDATA%\CheckMate\crash.log` et les erreurs dans
`%APPDATA%\CheckMate\checkmate.log` : joignez-les à votre signalement.

## En bref

- **Navigateur projet** : shots, départements, versions, pastilles d'état (frames manquantes, plage différente…).
- **Comparaison A / B** : A, B, côte à côte, split pivotable, différence, superposition de masques.
- **Couleur** : config OCIO ACES studio (ACES 2.0) précalculée, appliquée par la carte graphique.
- **Annotations** par frame, note et statut par version, export de la review.
- **Export vidéo** : MP4 H.264, ProRes 422 HQ / 4444, avec comparaison, incrustations et son.
- **Profils pipeline** : l'arborescence et la nomenclature d'un studio se décrivent sans toucher au code.

## Documentation

| Document | Contenu |
|---|---|
| [docs/utilisation.md](docs/utilisation.md) | Guide d'utilisation : fonctions, raccourcis, profils pipeline |
| [CHANGELOG.md](CHANGELOG.md) | Nouveautés de chaque version |
| [docs/developpement.md](docs/developpement.md) | Compiler, architecture du code, traductions, tests |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Proposer une modification (branches, PR, relecture) |
| [docs/branches.md](docs/branches.md) | Organisation des branches et règles |
| [docs/ci-cd.md](docs/ci-cd.md) | Intégration continue, Release, protection de `main` |
| [docs/publication.md](docs/publication.md) | Publier une version |
| [AGENTS.md](AGENTS.md) | Règles pour les agents IA (Claude Code, Codex…) |

## Licences tierces

Le dossier `ffmpeg\` livré dans le zip est une build GPL de [BtbN](https://github.com/BtbN/FFmpeg-Builds)
(avec x264) ; sa licence est dans `ffmpeg\LICENSE.txt`.
