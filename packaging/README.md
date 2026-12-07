# Livraison de CheckMate

Chaque version est livrée sous forme d'installateur `CheckMate_Setup_<build>.exe` (NSIS, `installer.nsi`) :
installation **par utilisateur** dans `%LOCALAPPDATA%\Programs\CheckMate`, sans droits administrateur,
raccourci dans le menu Démarrer, désinstallation dans Paramètres > Applications (clé `HKCU`).

Contenu installé :

- `CheckMate.exe` : `cargo build --release --target x86_64-pc-windows-gnu`
  (depuis Linux : `rustup target add x86_64-pc-windows-gnu`, paquet `mingw-w64`,
  et `WINDRES=x86_64-w64-mingw32-windres` pour intégrer l'icône `assets/checkmate.ico`).
- `ffmpeg\` : build BtbN **GPL shared** de FFmpeg (ffmpeg.exe, ffprobe.exe et ses DLL, avec libx264),
  utilisée pour les QuickTime et l'export vidéo. Non versionnée ici (binaires lourds).
- `exemples\` (ce dossier) : profils pipeline d'exemple.
- `README.md`.

Compiler l'installateur en local (Linux, paquets `mingw-w64` et `nsis`) :

```
WINDRES=x86_64-w64-mingw32-windres cargo build --release --target x86_64-pc-windows-gnu
packaging/build_installer.sh 0.4.11        # → dist/CheckMate_Setup_0.4.11.exe
```

Options de l'installateur : `/S` (silencieux), `/D=<dossier>` (en dernier), `/LANG=fr|en`, et `/UPDATE`
(utilisé par CheckMate : attend la fermeture de l'application, n'affiche que la progression, puis relance CheckMate).

## Releases automatiques

Pousser un tag `vX.Y.Z` (identique à la version de `Cargo.toml`) lance `.github/workflows/release.yml` :
compilation Windows, téléchargement de ffmpeg (BtbN GPL shared), compilation de l'installateur et publication
d'une Release GitHub avec `CheckMate_Setup_X.Y.Z.exe`. CheckMate (canal stable) propose la dernière Release. Les notes de version reprennent la section
« ## Nouveautés X.Y.Z » du README.

```
git tag v0.4.11 && git push origin v0.4.11
# ou : onglet Actions > Release > Run workflow, avec le tag v0.4.11
```

## Builds de test d'une branche

`.github/workflows/dev-build.yml` compile la branche poussée (`dev`, `dev/**`, ou n'importe quelle branche via
*Actions > Dev build > Run workflow*) et publie `CheckMate_Setup_X.Y.Z-g<commit>.exe` dans la pré-release
`dev-<branche>` (remplacée à chaque build, supprimée avec la branche). L'exe connaît son commit et sa branche
(variables de compilation `CHECKMATE_BUILD`, `CHECKMATE_CHANNEL`) : il suit cette branche par défaut.
Dans CheckMate : *Réglages > Général > Mises à jour > Build d'une branche*.

Dépôt privé : CheckMate a besoin d'un jeton GitHub en lecture (*Réglages > Général > Mises à jour*) pour voir
les Releases. Le dépôt interrogé peut être changé par la variable d'environnement `CHECKMATE_UPDATE_REPO`
(`propriétaire/dépôt`).
