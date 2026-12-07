# CI / CD

## Workflows

| Fichier | Déclencheur | Ce qu'il fait |
|---|---|---|
| `.github/workflows/ci.yml` | chaque PR, push sur `main`, manuel | compile, teste, vérifie format et clippy ; produit l'exe Windows et vérifie que l'installateur compile |
| `.github/workflows/release.yml` | tag `vX.Y.Z`, manuel | publie la Release (voir [publication.md](publication.md)) |
| `.github/dependabot.yml` | chaque mois | PR de mise à jour des actions et des dépendances Rust |

### Tâches de la CI

| Tâche | Bloquante | Détail |
|---|---|---|
| **Code modifié ?** | — | regarde si la PR, ou le push sur `main`, touche le code (`src/`, `assets/`, `build.rs`, `Cargo.*`, `rustfmt.toml`, `.cargo/`, workflows, `packaging/`) ; sinon les tâches suivantes sont sautées |
| **Linux (build + tests)** | oui | `cargo test --locked` (compile tout le programme) |
| **Windows (CheckMate.exe)** | oui | compilation croisée MinGW avec le profil `ci` ; l'exe est joint en artefact `CheckMate-exe-<commit>` pendant 7 jours, pour tester une PR sans compiler (à poser à la place de `CheckMate.exe` dans une installation) ; le script de l'installateur est aussi compilé (avec un ffmpeg factice, non joint) |
| **rustfmt** | oui | `cargo fmt --check`, réglages dans `rustfmt.toml` |
| **clippy** | oui | `cargo clippy --locked --all-targets -- -D warnings` : aucun avertissement accepté ; les lints écartés pour tout le dépôt sont dans `[lints.clippy]` de `Cargo.toml` |
| **CHANGELOG** | en partie | avertit si `src/`, `assets/` ou `Cargo.toml` changent sans `CHANGELOG.md` ; échoue si la section `## [Non publié]` a disparu |

`--locked` : une PR qui ajoute une dépendance doit aussi committer `Cargo.lock`.

Une tâche sautée (PR de documentation seule) compte comme réussie pour les vérifications obligatoires.
Sur `main`, le push d'une PR de documentation fusionnée ne compile rien non plus ; un lancement manuel
(**Run workflow**) compile toujours tout.

rustfmt et clippy utilisent une **version fixe de Rust** (`RUST_LINT` en tête de `ci.yml`), les autres tâches la
dernière stable : chaque version de Rust ajoute des lints, et une sortie de Rust ne doit pas faire échouer `main`.
Pour la monter : changer `RUST_LINT`, lancer `cargo +<version> clippy --all-targets -- -D warnings`, corriger, le
tout dans une PR `chore/`.

clippy ne tourne que pour Linux : le code `#[cfg(windows)]` n'est vérifié que par la compilation Windows. Pour le
passer à clippy en local (MinGW et la cible installés) :

```bash
WINDRES=x86_64-w64-mingw32-windres cargo clippy --all-targets --target x86_64-pc-windows-gnu -- -D warnings
```

### Durée de la CI

- **Doc seule** : rien n'est compilé, sur une PR comme après sa fusion sur `main` ; la CI se termine en quelques
  secondes.
- **Cache** : `Swatinem/rust-cache` garde les dépendances compilées. Seuls les pushs sur `main` écrivent le cache ;
  les PR le lisent sans en écrire un chacune (moins d'envois, et le quota de 10 Go de cache n'est pas saturé).
  Conséquence : une PR qui change `Cargo.lock` recompile ses dépendances à chaque push.
- **CI de `main` jamais annulée** : chaque push sur `main` a sa propre CI, qui va au bout. Avec un groupe de
  concurrence commun, un push en attente était annulé par le suivant et le cache n'était presque jamais rafraîchi.
- **MinGW x86_64 seul** : la tâche Windows et la Release n'installent que `gcc-mingw-w64-x86-64` et
  `binutils-mingw-w64-x86-64`, pas tout `mingw-w64` (i686 et g++ en plus), dont l'installation a pu prendre plus
  de 10 minutes.
- **Pas d'infos de débogage** (`CARGO_PROFILE_DEV_DEBUG=0`) pour les tests et clippy.
- **Pas de compilation en double** : `cargo test` suffit, sans `cargo build --all-targets` avant.
- **Profil `ci`** pour l'exe des PR : comme `release` mais sans LTO et en 16 unités de compilation. L'exe est un peu
  moins rapide que celui de la Release, ce qui suffit pour le tester ; la Release garde le profil `release`.
- Tâches en parallèle, `timeout-minutes` sur chacune, et une PR qui reçoit un nouveau push annule la CI en cours.

## Protection de `main`

À régler une fois par le mainteneur (**Settings > Rules > Rulesets**, ou **Settings > Branches**) :

- Pull request obligatoire avant fusion, **1 approbation**, approbations annulées si de nouveaux commits arrivent,
  relecture des propriétaires du code (`.github/CODEOWNERS`).
- Vérifications obligatoires : `Linux (build + tests)`, `Windows (CheckMate.exe)`, `rustfmt`, `clippy` ; branche à
  jour avant fusion.
- Historique linéaire ; force-push et suppression interdits.
- Les administrateurs ne contournent pas ces règles.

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
  "required_status_checks": { "strict": true, "contexts": ["Linux (build + tests)", "Windows (CheckMate.exe)", "rustfmt", "clippy"] },
  "enforce_admins": true,
  "required_pull_request_reviews": {
    "required_approving_review_count": 1,
    "dismiss_stale_reviews": true,
    "require_code_owner_reviews": true
  },
  "restrictions": null,
  "required_linear_history": true,
  "allow_force_pushes": false,
  "allow_deletions": false
}
EOF
```

Avec un seul mainteneur, GitHub ne permet pas d'approuver sa propre PR : tant que c'est le cas, mettez
`required_approving_review_count` à 0 (la PR et la CI restent obligatoires ; une relecture par un agent peut se
faire en commentaire) et repassez à 1 quand d'autres personnes contribuent. Un agent piloté en direct par le
mainteneur peut alors fusionner à sa demande ; la protection s'applique à lui comme à un humain.
