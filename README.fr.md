<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/checkmate_light.png">
    <img src="assets/checkmate.png" width="128" alt="Icône de CheckMate">
  </picture>
</p>

<h1 align="center">CheckMate</h1>

<p align="center">
  <a href="https://github.com/NpuiGit/CheckMate/actions/workflows/ci.yml"><img src="https://github.com/NpuiGit/CheckMate/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/NpuiGit/CheckMate/releases/latest"><img src="https://img.shields.io/github/v/release/NpuiGit/CheckMate" alt="Release"></a>
</p>

<p align="center"><a href="README.md">English</a> | <b>Français</b></p>

Lecteur de vérification des sorties par département (animation, compositing, edit_cut, flame, fx, labo,
lighting, motion, paint, roto, ia) d'un projet CG / pub : lecture rapide des séquences EXR, JPG, PNG, TIFF, WebP et des QuickTime,
comparaison A / B, couleur ACES 2.0 sur la carte graphique, annotations et export vidéo.

Un programme Windows (64 bits), `CheckMate.exe`, écrit en Rust (egui + wgpu). Interface en français et en anglais.

![CheckMate : deux versions de compositing comparées en split, frames manquantes signalées dans la barre de temps](docs/images/compare-split.png)

## Installer et lancer

1. Téléchargez `CheckMate_vX.Y.Z_Setup.exe` depuis la
   [dernière Release](https://github.com/NpuiGit/CheckMate/releases/latest).
2. Lancez-le : l'installation se fait pour vous seul, **sans droits administrateur**, dans
   `%LOCALAPPDATA%\Programs\CheckMate`. Cochez les raccourcis voulus (menu Démarrer, Bureau) et
   **Ouvrir avec CheckMate** dans le menu clic droit de l'Explorateur.
3. Lancez CheckMate depuis le menu Démarrer, le Bureau ou la dernière page de l'installateur.

L'installateur n'est pas signé : Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » ;
cliquez **Informations complémentaires**, puis **Exécuter quand même**.

- **Mettre à jour** : lancez l'installateur de la nouvelle version, par-dessus (fermez CheckMate avant ; les
  raccourcis et le menu clic droit choisis la fois précédente sont repris).
- **Désinstaller** : Paramètres > Applications > Applications installées > CheckMate.
- Les réglages, annotations, projets et modèles (`%APPDATA%\CheckMate\`) sont conservés dans les deux cas.
- **Déploiement sur plusieurs postes** : `CheckMate_vX.Y.Z_Setup.exe /S` installe sans question (ajouter
  `/DESKTOP` pour le raccourci sur le Bureau, `/NOSTARTMENU` pour ne pas en mettre dans le menu Démarrer,
  `/NOCONTEXTMENU` pour ne pas l'ajouter au menu clic droit, `/D=C:\chemin` en dernier pour un autre dossier) ; `Uninstall.exe /S` dans le dossier d'installation désinstalle.

Le dossier `ffmpeg\` installé à côté de `CheckMate.exe` sert à lire les QuickTime / MP4 et à l'export vidéo.

En cas de plantage, le détail est écrit dans `%APPDATA%\CheckMate\crash.log` et les erreurs dans
`%APPDATA%\CheckMate\checkmate.log` : joignez-les à votre signalement.

## En bref

- **Navigateur projet** : shots, départements, versions, pastilles d'état (frames manquantes, plage différente…).
- **Comparaison A / B** : A, B, côte à côte, split pivotable, différence, superposition de masques.
- **Assemble** : lecture des shots les uns après les autres, avec leurs cuts et leurs poignées, sur une petite timeline de montage.
- **Couleur** : OpenColorIO intégré, config ACES studio (ACES 2.0) par défaut ou config OCIO du studio (fichier
  .ocio, variable OCIO, règles de fichiers) ; appliquée par la carte graphique, vidéos HDR (PQ, HLG) reconnues.
- **Annotations** sous forme de notes de review (commentaire, dessins, plage de frames, images de référence), export de la review en PDF.
- **Export vidéo** : MP4 H.264, ProRes 422 HQ / 4444, avec comparaison, incrustations et son.
- **Projets** : passage d'un projet et d'un sous-dossier (shots, assets…) à l'autre, bookmarks ; l'arborescence et la
  nomenclature d'un studio se décrivent sans toucher au code et se réutilisent avec des modèles.

| Annotations et notes de review | Roto en superposition sur la plate |
|---|---|
| ![Annotations : ellipse, flèche et texte sur la frame, note de la version](docs/images/annotations.png) | ![Roto chargée en A, plate mise en B automatiquement, matte coloré et contour](docs/images/roto-overlay.png) |
| **Correction couleur** | **Export vidéo** |
| ![Fenêtre de correction couleur : saturation, contraste, gamma, gain, offset, teinte](docs/images/color-correction.png) | ![Fenêtre d'export vidéo : source, taille, format, incrustations, son](docs/images/export-video.png) |

D'autres captures dans le [guide d'utilisation](docs/usage.fr.md).

## Documentation

Le guide d'utilisation existe en français ; la documentation technique est en anglais.

| Document | Contenu |
|---|---|
| [docs/usage.fr.md](docs/usage.fr.md) | Guide d'utilisation : fonctions, raccourcis, projets et modèles |
| [CHANGELOG.md](CHANGELOG.md) | Nouveautés de chaque version (en anglais) |
| [CONTRIBUTING.md](CONTRIBUTING.md), [docs/](docs/) | Contribuer, compiler, CI, publication (en anglais) |

## Licence

CheckMate est un logiciel libre : vous pouvez le redistribuer et/ou le modifier selon les termes de la
[licence publique générale GNU](LICENSE) (GPL), version 3 ou (à votre choix) toute version ultérieure. Il est
fourni sans aucune garantie.

## Licences tierces

Le dossier `ffmpeg\` livré par l'installateur est une build GPL de [FFmpeg-Builds](https://github.com/FFmpeg-Builds/FFmpeg-Builds)
(avec x264) ; sa licence est dans `ffmpeg\LICENSE.txt`.

OpenColorIO et ses dépendances (yaml-cpp, Expat, Imath, pystring, zlib, minizip-ng) sont compilés dans
`CheckMate.exe`, comme les icônes de l'interface, de [Phosphor](https://phosphoricons.com) (MIT) ; leurs licences sont
dans `third-party-licenses.txt`.
