# CheckMate

[![CI](https://github.com/NpuiGit/CheckMate/actions/workflows/ci.yml/badge.svg)](https://github.com/NpuiGit/CheckMate/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/NpuiGit/CheckMate)](https://github.com/NpuiGit/CheckMate/releases/latest)

Lecteur de vérification des sorties par département (animation, compositing, fx, labo, lighting, motion,
paint, roto, ia) d'un projet CG / pub : lecture rapide des séquences EXR, JPG, PNG, TIFF et des QuickTime,
comparaison A / B, couleur ACES 2.0 sur la carte graphique, annotations et export vidéo.

Un programme Windows (64 bits), `CheckMate.exe`, écrit en Rust (egui + wgpu).

## Installer et lancer

1. Téléchargez `CheckMate_vX.Y.Z_Setup.exe` depuis la
   [dernière Release](https://github.com/NpuiGit/CheckMate/releases/latest).
2. Lancez-le : l'installation se fait pour vous seul, **sans droits administrateur**, dans
   `%LOCALAPPDATA%\Programs\CheckMate`. Cochez les raccourcis voulus (menu Démarrer, Bureau).
3. Lancez CheckMate depuis le menu Démarrer, le Bureau ou la dernière page de l'installateur.

L'installateur n'est pas signé : Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » ;
cliquez **Informations complémentaires**, puis **Exécuter quand même**.

- **Mettre à jour** : lancez l'installateur de la nouvelle version, par-dessus (fermez CheckMate avant ; les
  raccourcis choisis la fois précédente sont repris).
- **Désinstaller** : Paramètres > Applications > Applications installées > CheckMate.
- Les réglages, annotations et profils (`%APPDATA%\CheckMate\`) sont conservés dans les deux cas.
- **Déploiement sur plusieurs postes** : `CheckMate_vX.Y.Z_Setup.exe /S` installe sans question (ajouter
  `/DESKTOP` pour le raccourci sur le Bureau, `/NOSTARTMENU` pour ne pas en mettre dans le menu Démarrer,
  `/D=C:\chemin` en dernier pour un autre dossier) ; `Uninstall.exe /S` dans le dossier d'installation désinstalle.

Le dossier `ffmpeg\` installé à côté de `CheckMate.exe` sert à lire les QuickTime / MP4 et à l'export vidéo.

En cas de plantage, le détail est écrit dans `%APPDATA%\CheckMate\crash.log` et les erreurs dans
`%APPDATA%\CheckMate\checkmate.log` : joignez-les à votre signalement.

## En bref

- **Navigateur projet** : shots, départements, versions, pastilles d'état (frames manquantes, plage différente…).
- **Comparaison A / B** : A, B, côte à côte, split pivotable, différence, superposition de masques.
- **Couleur** : OpenColorIO intégré, config ACES studio (ACES 2.0) par défaut ou config OCIO du studio (fichier
  .ocio, variable OCIO, règles de fichiers) ; appliquée par la carte graphique, vidéos HDR (PQ, HLG) reconnues.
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

Le dossier `ffmpeg\` livré par l'installateur est une build GPL de [BtbN](https://github.com/BtbN/FFmpeg-Builds)
(avec x264) ; sa licence est dans `ffmpeg\LICENSE.txt`.

OpenColorIO et ses dépendances (yaml-cpp, Expat, Imath, pystring, zlib, minizip-ng) sont compilés dans
`CheckMate.exe` ; leurs licences sont dans `licences-tierces.txt`.
