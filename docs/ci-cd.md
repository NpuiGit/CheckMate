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
3. la même chose avec `--target x86_64-pc-windows-gnu --no-default-features` : vérifie le code `#[cfg(windows)]`
   **sans installer MinGW** (clippy n'édite pas les liens ; sans OpenColorIO, dont la compilation demanderait le
   C++ de MinGW, et dont le code Rust est le même que sous Linux) ;
4. `cargo test --locked`.

`--locked` : une PR qui ajoute une dépendance doit aussi committer `Cargo.lock`.

OpenColorIO, compilé par `build.rs` (voir [developpement.md](developpement.md#couleur)), est gardé dans
`~/.cache/checkmate-ocio` (variable `CHECKMATE_OCIO_CACHE`) avec son propre cache `actions/cache`, dont la clé
suit `build.rs` : environ 2 minutes de plus seulement quand `build.rs` change. Les tâches qui compilent l'exe
Windows (Exe Windows, Dev build, Release) installent aussi `g++-mingw-w64-x86-64`.

Tout tourne avec une **version fixe de Rust** (`RUST_VERSION` en tête de `ci.yml`) : une sortie de Rust apporte
de nouveaux lints et ne doit pas casser `main`. Pour la monter : changer `RUST_VERSION`, lancer
`cargo +<version> clippy --all-targets -- -D warnings`, corriger, le tout dans une PR `chore/`.

Même vérification en local, avant de pousser :

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo clippy --all-targets --target x86_64-pc-windows-gnu --no-default-features -- -D warnings && cargo test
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
branche, pas sa fusion avec `main`) à l'étiquetage puis à chaque push, et le joint en artefact
`checkmate-dev-pr<N>` (`checkmate.exe` + `dev-build.json`) pendant 14 jours ; le build suivant remplace le
précédent. À la fermeture de la PR, l'artefact est supprimé. Sans l'étiquette, rien n'est compilé.

Dans CheckMate, **Aide > Builds de dev…** liste ces artefacts (une ligne par PR : branche, commit, date), les
télécharge dans `%LOCALAPPDATA%\CheckMate\dev\pr<N>\` et les lance **à côté** de la version installée, avec son
ffmpeg (variable `CHECKMATE_FFMPEG_DIR`). Le build connaît sa branche, son commit et sa PR
(`CHECKMATE_DEV_BRANCH`, `CHECKMATE_DEV_SHA`, `CHECKMATE_DEV_PR`, lus à la compilation) et les affiche dans son
titre. Le jeton GitHub doit avoir le droit **Actions : lecture**. Le téléchargement passe par
`productionresultssa*.blob.core.windows.net` (stockage des artefacts GitHub) : un pare-feu de studio doit le laisser
passer.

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

## Protection de `main`

Réglée pour une petite équipe (2 ou 3 personnes) qui veut itérer vite. À régler une fois par le mainteneur
(**Settings > Branches**) :

- Pull request obligatoire avant fusion, **sans approbation obligatoire** : une relecture se demande quand elle
  est utile, elle ne bloque pas chaque correctif.
- Une seule vérification obligatoire : **`CI`**. Branche **pas** obligatoirement à jour avant fusion (pas de
  cascade de « Update branch » + nouvelle CI quand plusieurs PR fusionnent le même jour) : la CI de `main`
  attrape le cas rare où deux PR compatibles séparément ne le sont pas ensemble.
- Historique linéaire ; force-push et suppression interdits.

Réglages du dépôt (**Settings > General > Pull Requests**) :

- autoriser uniquement **Squash merging** (titre et description de la PR comme message) ;
- **Automatically delete head branches**.

Même chose en ligne de commande (à lancer par le mainteneur, avec `gh` connecté) :

```bash
gh api -X PATCH repos/NpuiGit/CheckMate -F allow_squash_merge=true -F allow_merge_commit=false -F allow_rebase_merge=false -F delete_branch_on_merge=true -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY
```

```bash
gh api -X PUT repos/NpuiGit/CheckMate/branches/main/protection --input - <<'EOF'
{
  "required_status_checks": { "strict": false, "contexts": ["CI"] },
  "enforce_admins": false,
  "required_pull_request_reviews": { "required_approving_review_count": 0 },
  "restrictions": null,
  "required_linear_history": true,
  "allow_force_pushes": false,
  "allow_deletions": false
}
EOF
```

Un agent piloté en direct par le mainteneur peut fusionner à sa demande ; la protection s'applique à lui comme à
un humain.
