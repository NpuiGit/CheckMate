# Livraison de CheckMate

Chaque version est livrée en zip `CheckMate_v<version>.zip` dont le dossier racine s'appelle exactement
`CheckMate` (sans numéro de version), pour pouvoir dézipper par-dessus l'installation existante.

Contenu du dossier `CheckMate` :

- `CheckMate.exe` : `cargo build --release --target x86_64-pc-windows-gnu`
  (depuis Linux : `rustup target add x86_64-pc-windows-gnu`, paquet `mingw-w64`,
  et `WINDRES=x86_64-w64-mingw32-windres` pour intégrer l'icône `assets/checkmate.ico`).
- `CheckMate.bat` (ce dossier) : lance l'exe et recrée le raccourci `CheckMate.lnk` avec l'icône.
- `ffmpeg\` : build BtbN **GPL shared** de FFmpeg (ffmpeg.exe, ffprobe.exe et ses DLL, avec libx264),
  utilisée pour les QuickTime et l'export vidéo. Non versionnée ici (binaires lourds).
- `exemples\` (ce dossier) : profils pipeline d'exemple.
- `source\` : copie de ce dépôt (sans `target/`).
