# Publier une version

Réservé au mainteneur et à Paul (collaborateur chargé des versions). Un agent IA peut dérouler ces étapes **seulement sous son contrôle direct** : le mainteneur
suit la session et demande explicitement la publication, avec le numéro de version. Un agent autonome (tâche
planifiée, déclenchée par un commentaire ou un autre agent) ne change pas la version, ne pose pas de tag et ne
lance pas la Release. Conditions complètes : [AGENTS.md](../AGENTS.md#fusion-et-publication--seulement-sous-contrôle-direct).

## Numérotation

`0.MINEUR.CORRECTIF` (ex. `0.4.10`) :

- **CORRECTIF** : corrections et petites améliorations ;
- **MINEUR** : ensemble de fonctions notable ou changement de comportement (ex. 0.3 → 0.4 : export vidéo) ;
- le passage en `1.0.0` marquera une version jugée complète et stable.

**Préversion** : `X.Y.Z-beta.N` (puis `-rc.N` au besoin), mêmes étapes avec ce numéro dans `Cargo.toml` et le
tag `vX.Y.Z-beta.N`. La Release est publiée comme *pre-release*, jamais « Latest » : CheckMate ne la propose qu'aux
utilisateurs qui ont coché « Proposer aussi les préversions ». La section du CHANGELOG est facultative pour une
préversion (sans elle, les notes disent seulement « Version X.Y.Z-beta.N »).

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
   Les tags `v*` sont protégés : seul le mainteneur peut pousser un tag ; Paul et les autres collaborateurs
   passent par **Run workflow** (voir [ci-cd.md](ci-cd.md#protection-de-main-et-des-tags)).

Le workflow `.github/workflows/release.yml` :

- vérifie que le commit est sur `main` et que la version de `Cargo.toml` correspond au tag ;
- compile `CheckMate.exe` pour Windows (`x86_64-pc-windows-gnu`, icône intégrée) ;
- télécharge ffmpeg (build BtbN **GPL shared**, avec libx264) ;
- assemble l'installateur avec `packaging/assembler.sh` (NSIS) et publie la Release `CheckMate X.Y.Z`, avec la
  section `## [X.Y.Z]` de `CHANGELOG.md` comme notes. Relancé sur un tag existant, il remplace l'installateur et
  les notes. Un tag avec suffixe (`vX.Y.Z-beta.N`) est publié comme *pre-release*.

CheckMate lit ces Releases pour ses mises à jour (`src/updater.rs`) : la Release doit garder un fichier
`*_Setup.exe` ; l'empreinte SHA-256 donnée par GitHub est vérifiée après le téléchargement.

Les sources de chaque version sont jointes automatiquement par GitHub à la Release (« Source code »).

## L'installateur

`CheckMate_vX.Y.Z_Setup.exe`, seul fichier de la Release. Script : `packaging/installateur/checkmate.nsi`.

- Installation **pour l'utilisateur**, sans droits administrateur : `%LOCALAPPDATA%\Programs\CheckMate` par défaut,
  entrée dans « Applications installées » (clé `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\CheckMate`).
- Composants : raccourci **menu Démarrer** (coché par défaut) et **Bureau** (décoché). À une mise à jour, les
  raccourcis présents sont repris, et ceux qu'on décoche sont retirés.
- Mise à jour par-dessus : l'installateur attend que CheckMate soit fermé, vide `ffmpeg\`, `docs\` et `exemples\`
  puis recopie tout.
- Désinstallation : retire les fichiers installés et les raccourcis ; jamais `%APPDATA%\CheckMate` (données
  utilisateur).
- Langue : français si Windows est en français, anglais sinon.
- Ligne de commande : `/S` (silencieux), `/DESKTOP`, `/NOSTARTMENU`, `/RELAUNCH` (relance CheckMate à la fin),
  `/D=chemin` (en dernier). En silencieux, il attend jusqu'à 30 s que CheckMate se ferme. La mise à jour depuis
  l'application le lance avec `/S /RELAUNCH /D=<dossier de l'exe>`.
- Non signé : SmartScreen avertit au premier lancement (voir le README).

| Installé dans le dossier | Origine |
|---|---|
| `CheckMate.exe` | `cargo build --release --target x86_64-pc-windows-gnu` |
| `README.md`, `CHANGELOG.md`, `docs\utilisation.md` | racine du dépôt |
| `exemples\` | `packaging/exemples/` (profils pipeline d'exemple) |
| `ffmpeg\` | ffmpeg.exe, ffprobe.exe et leurs DLL, `LICENSE.txt` (non versionné ici : binaires lourds) |
| `Uninstall.exe` | créé par l'installateur |

Pour construire l'installateur en local (Linux, paquets `nsis` et `mingw-w64`) :

```bash
WINDRES=x86_64-w64-mingw32-windres cargo build --release --target x86_64-pc-windows-gnu
```

```bash
packaging/assembler.sh X.Y.Z target/x86_64-pc-windows-gnu/release/checkmate.exe chemin/vers/ffmpeg/bin
```
