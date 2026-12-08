# Packaging

- `installateur/checkmate.nsi` : installateur Windows (NSIS), pour l'utilisateur seul, raccourcis menu Démarrer /
  Bureau au choix.
- `assembler.sh` : prépare `dist/CheckMate/` et construit `CheckMate_vX.Y.Z_Setup.exe` (utilisé par la
  Release, lançable en local).
- `exemples/` : profil pipeline d'exemple `exemple_autre_studio.json` (installé dans `exemples\`).

Détails de l'installateur et procédure de publication : [docs/publication.md](../docs/publication.md).
