# Publier une version

Réservé au mainteneur. Un agent IA peut dérouler ces étapes **seulement sous son contrôle direct** : le mainteneur
suit la session et demande explicitement la publication, avec le numéro de version. Un agent autonome (tâche
planifiée, déclenchée par un commentaire ou un autre agent) ne change pas la version, ne pose pas de tag et ne
lance pas la Release. Conditions complètes : [AGENTS.md](../AGENTS.md#fusion-et-publication--seulement-sous-contrôle-direct).

## Numérotation

`0.MINEUR.CORRECTIF` (ex. `0.4.10`) :

- **CORRECTIF** : corrections et petites améliorations ;
- **MINEUR** : ensemble de fonctions notable ou changement de comportement (ex. 0.3 → 0.4 : export vidéo) ;
- le passage en `1.0.0` marquera une version jugée complète et stable.

## Étapes

1. Sur une branche `chore/version-X.Y.Z` :
   - `version = "X.Y.Z"` dans `Cargo.toml` (puis `cargo build` pour mettre à jour `Cargo.lock`) ;
   - dans `CHANGELOG.md`, renommer `## [Non publié]` en `## [X.Y.Z]` et rouvrir une section
     `## [Non publié]` vide au-dessus.
2. PR vers `main`, CI verte, fusion.
3. Tag sur `main` :

   ```bash
   git switch main && git pull
   ```

   ```bash
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

   ou : onglet **Actions > Release > Run workflow**, branche `main`, tag `vX.Y.Z` (le tag est créé à la publication).

Le workflow `.github/workflows/release.yml` :

- vérifie que le commit est sur `main` et que la version de `Cargo.toml` correspond au tag ;
- compile `CheckMate.exe` pour Windows (`x86_64-pc-windows-gnu`, icône intégrée) ;
- télécharge ffmpeg (build BtbN **GPL shared**, avec libx264) ;
- assemble le zip et publie la Release `CheckMate X.Y.Z`, avec la section `## [X.Y.Z]` de `CHANGELOG.md`
  comme notes. Relancé sur un tag existant, il remplace le zip et les notes.

## Contenu du zip

`CheckMate_vX.Y.Z.zip`, dont le dossier racine s'appelle exactement `CheckMate` (sans numéro de version), pour
dézipper par-dessus l'installation existante :

| Élément | Origine |
|---|---|
| `CheckMate.exe` | `cargo build --release --target x86_64-pc-windows-gnu` |
| `CheckMate.bat` | `packaging/CheckMate.bat` |
| `README.md`, `CHANGELOG.md`, `docs\` | racine du dépôt |
| `exemples\` | `packaging/exemples/` (profils pipeline d'exemple) |
| `ffmpeg\` | ffmpeg.exe, ffprobe.exe et leurs DLL, `LICENSE.txt` (non versionné ici : binaires lourds) |
| `source\` | copie du dépôt au commit publié (sans `.github`) |
