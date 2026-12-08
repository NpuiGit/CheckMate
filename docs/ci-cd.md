# CI / CD

## Workflows

| Fichier | Déclencheur | Ce qu'il fait |
|---|---|---|
| `.github/workflows/ci.yml` | chaque PR ; push sur `main` qui change `Cargo.lock` ou `ci.yml` ; manuel | une tâche **CI** : format, clippy (Linux et Windows), tests ; à la demande, l'exe Windows |
| `.github/workflows/release.yml` | tag `vX.Y.Z` (ou `vX.Y.Z-beta.N` : pre-release), manuel | publie la Release (voir [publication.md](publication.md)) |
| `.github/workflows/dev-build.yml` | PR avec l'étiquette `dev-build` (chaque push), fermeture de PR | build de dev Windows de la PR, lancé depuis CheckMate (voir ci-dessous) |
| `.github/dependabot.yml` | chaque mois | PR de mise à jour des actions et des dépendances Rust |

### La tâche CI

Une seule tâche, environ **1 minute** avec le cache, dans cet ordre :

1. `cargo fmt --check` (réglages dans `rustfmt.toml`) ;
2. `cargo clippy --locked --all-targets -- -D warnings` : aucun avertissement accepté ; les lints écartés pour tout
   le dépôt sont dans `[lints.clippy]` de `Cargo.toml` ;
3. la même chose avec `--target x86_64-pc-windows-gnu` : vérifie le code `#[cfg(windows)]` **sans installer
   MinGW** (clippy n'édite pas les liens) ;
4. `cargo test --locked`.

`--locked` : une PR qui ajoute une dépendance doit aussi committer `Cargo.lock`.

Tout tourne avec une **version fixe de Rust** (`RUST_VERSION` en tête de `ci.yml`) : une sortie de Rust apporte
de nouveaux lints et ne doit pas casser `main`. Pour la monter : changer `RUST_VERSION`, lancer
`cargo +<version> clippy --all-targets -- -D warnings`, corriger, le tout dans une PR `chore/`.

Même vérification en local, avant de pousser :

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo clippy --all-targets --target x86_64-pc-windows-gnu -- -D warnings && cargo test
```

(une fois : `rustup target add x86_64-pc-windows-gnu`, MinGW n'est pas nécessaire.)

### Exe Windows à tester

Il n'est plus compilé à chaque PR (l'installation de MinGW par `apt-get` prenait parfois plus de 20 minutes).
Pour l'obtenir : **Actions > CI > Run workflow**, choisir la branche. La tâche **Exe Windows** compile
`CheckMate.exe` (profil `ci` : comme `release`, sans LTO), le joint en artefact `CheckMate-exe-<commit>` pendant
7 jours (à poser à la place de `CheckMate.exe` dans une installation) et vérifie que le script de l'installateur
compile. La Release, elle, compile toujours l'exe complet.

### Builds de dev des PR

Pour essayer une PR dans CheckMate avant de la fusionner : lui mettre l'étiquette **`dev-build`** (à créer une
fois dans le dépôt). Le workflow **Dev build** compile alors l'exe Windows de la branche (le commit de la
branche, pas sa fusion avec `main`) à l'étiquetage puis à chaque push. La tâche **Publication du build de dev**
le range ensuite dans la préversion GitHub **`dev-builds`** (créée au premier build, jamais marquée « Latest ») :
fichier `checkmate-dev-pr<N>.zip` (`checkmate.exe` + `dev-build.json`), avec pour étiquette « branche @ commit ».
Le build suivant remplace le fichier ; à la fermeture de la PR, il est supprimé. Sans l'étiquette, rien n'est
compilé.

La compilation (code de la PR) n'a que le droit de lecture ; seule la tâche de publication, qui n'exécute aucun
code de la PR, peut écrire dans le dépôt. Une PR venue d'un fork n'a pas ce droit : elle n'a pas de build de dev.
Le tag `dev-builds` ne commence pas par `v` : il ne déclenche pas le workflow Release, et CheckMate ne le
propose jamais comme mise à jour.

Dans CheckMate, **Aide > Builds de dev…** lit cette préversion (API publique, sans jeton), liste ses builds
(une ligne par PR : branche, commit, date), les télécharge dans `%LOCALAPPDATA%\CheckMate\dev\pr<N>\` et les
lance **à côté** de la version installée, avec son ffmpeg (variable `CHECKMATE_FFMPEG_DIR`). Le build connaît sa
branche, son commit et sa PR (`CHECKMATE_DEV_BRANCH`, `CHECKMATE_DEV_SHA`, `CHECKMATE_DEV_PR`, lus à la
compilation) et les affiche dans son titre. Le téléchargement passe, comme celui des mises à jour, par
`github.com` puis le stockage des fichiers de release (`*.githubusercontent.com`).

### Vitesse

- **Cache** `Swatinem/rust-cache` : `main` écrit le cache lu par toutes les PR. Une PR qui change `Cargo.lock`
  recompile ses dépendances au premier push et écrit son propre cache, lu par ses pushs suivants (rien n'est
  écrit quand le cache restauré correspondait déjà).
- **opt-level 0** : le projet compile les dépendances en opt-level 3 en local (`[profile.dev.package."*"]`)
  pour que l'appli de développement reste fluide ; la CI le remet à 0 (ajouté à `.cargo/config.toml` dans la tâche).
  Les tests durent une seconde, la compilation à froid est environ 3 fois plus courte, et clippy et les tests
  partagent les build scripts et proc-macros.
- Un nouveau push sur une PR annule la CI en cours.
- Pas d'infos de débogage (`CARGO_PROFILE_DEV_DEBUG=0`).
- Plus de tâche séparée par vérification : une seule installation de Rust et un seul cache.

### Quand la CI tourne (le moins souvent possible)

- **PR** : toujours, mais si elle ne touche que la doc (`*.md`, `docs/`) ou seulement les lignes `version = …` de
  `Cargo.toml` / `Cargo.lock` (PR `chore/version-X.Y.Z`), la première étape le détecte et saute tout le reste :
  quelques secondes, et `CI` compte comme réussie pour la vérification obligatoire (un filtre `paths` sur le
  déclencheur la laisserait en attente).
- **`main`** : seulement quand `Cargo.lock` ou `ci.yml` change, pour réécrire le cache. Le code a déjà été vérifié
  par la PR ; un changement de version de CheckMate ne change pas la clé du cache (`rust-cache` l'ignore).
- **Release** : sa propre compilation de l'exe, rien de plus.

Pour une version : la PR de fonctionnalité (1 CI), la PR de version (rien), les fusions sur `main` (rien, sauf
nouvelle dépendance), le tag (la Release).

## Protection de `main` et des tags

Le dépôt est public : les règles passent par deux **rulesets** GitHub, décrits dans
[`.github/rulesets/`](../.github/rulesets/). Les modifier là d'abord (par une PR), puis les réimporter.

**`main`** ([main.json](../.github/rulesets/main.json)) :

- pull request obligatoire, aucun push direct ;
- **1 approbation** obligatoire ; un nouveau commit annule l'approbation. GitHub ne laisse jamais l'auteur
  approuver sa propre PR : les PR de Npui (et celles qu'un agent ouvre avec son compte) sont approuvées par
  Paul (`paul-charp`), celles de Paul par Npui ;
- vérification obligatoire : **`CI`** (format, clippy Linux et Windows, tests), et branche **à jour avec
  `main`** avant la fusion (bouton « Update branch ») ;
- fusion en **squash** uniquement, historique linéaire ; force-push et suppression interdits ;
- contournement : le rôle **admin** du dépôt (Npui, propriétaire), en mode « pull request seulement » : il peut
  fusionner une PR sans approbation en cochant « Merge without waiting for requirements to be met », mais ne
  peut pas pousser directement sur `main`. Un agent n'utilise jamais ce contournement (voir AGENTS.md).

**Tags `v*`** ([tags.json](../.github/rulesets/tags.json)) : création, déplacement et suppression interdits,
sauf au rôle admin (Npui) et à **GitHub Actions**. Un collaborateur en écriture (Paul) publie donc une version
par **Actions > Release > Run workflow** : c'est le workflow qui crée le tag (voir
[publication.md](publication.md)). Un dépôt personnel n'accepte pas un compte nommé dans la liste de
contournement : pour que Paul puisse aussi pousser un tag à la main, il faudrait transférer le dépôt dans une
organisation GitHub (gratuite) et l'y nommer admin ou membre d'une équipe autorisée.

### Mise en place (une fois, par le mainteneur)

1. **Settings > General > Pull Requests** : décocher *Allow merge commits* et *Allow rebase merging*, garder
   *Allow squash merging* avec *Default to pull request title and description* ; cocher *Always suggest
   updating pull request branches* et *Automatically delete head branches*.
2. **Settings > Rules > Rulesets > New ruleset > Import a ruleset** : importer `.github/rulesets/main.json`,
   vérifier, **Create**. Recommencer avec `.github/rulesets/tags.json`.

Même chose en ligne de commande (avec `gh` connecté au compte du mainteneur) :

```bash
gh api -X PATCH repos/NpuiGit/CheckMate -F allow_squash_merge=true -F allow_merge_commit=false -F allow_rebase_merge=false -F delete_branch_on_merge=true -F allow_update_branch=true -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY
```

```bash
gh api -X POST repos/NpuiGit/CheckMate/rulesets --input .github/rulesets/main.json
gh api -X POST repos/NpuiGit/CheckMate/rulesets --input .github/rulesets/tags.json
```

Un agent piloté en direct par le mainteneur peut fusionner à sa demande ; les règles s'appliquent à lui comme à
un humain, contournement exclu.
