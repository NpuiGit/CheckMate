# CI / CD

## Workflows

| Fichier | Déclencheur | Ce qu'il fait |
|---|---|---|
| `.github/workflows/ci.yml` | chaque PR, push sur `main`, manuel | compile et teste ; produit l'exe Windows |
| `.github/workflows/release.yml` | tag `vX.Y.Z`, manuel | publie la Release (voir [publication.md](publication.md)) |
| `.github/dependabot.yml` | chaque mois | PR de mise à jour des actions et des dépendances Rust |

### Tâches de la CI

| Tâche | Bloquante | Détail |
|---|---|---|
| **Linux (build + tests)** | oui | `cargo build --locked --all-targets`, `cargo test --locked` |
| **Windows (CheckMate.exe)** | oui | compilation croisée MinGW, comme la Release ; l'exe est joint en artefact `CheckMate-exe-<commit>` pendant 7 jours, pour tester une PR sans compiler |
| **Qualité (rustfmt, clippy)** | non | `cargo fmt --check` et `cargo clippy` : signalés mais pas encore bloquants |
| **CHANGELOG** | en partie | avertit si `src/`, `assets/` ou `Cargo.toml` changent sans `CHANGELOG.md` ; échoue si la section `## [Non publié]` a disparu |

`--locked` : une PR qui ajoute une dépendance doit aussi committer `Cargo.lock`.

### Cache et durée

- Le cache Rust (`Swatinem/rust-cache`) n'est **écrit que par la CI de `main`** ; les PR le lisent. Un cache
  écrit par une PR ne sert qu'à cette PR et pousse hors du quota (10 Go) celui de `main`.
- Chaque push sur `main` a sa propre CI, qui va au bout (pas d'annulation) : sinon le cache ne serait presque
  jamais rafraîchi. Sur une PR, un nouveau commit annule la CI en cours.
- La tâche Windows (et la Release) n'installe que `gcc-mingw-w64-x86-64` et `binutils-mingw-w64-x86-64`, pas tout `mingw-w64`
  (i686 et g++ en plus), dont l'installation a pu prendre plus de 10 minutes.

### Rendre la qualité bloquante

Le code est formaté par `rustfmt` mais clippy relève une soixantaine d'avertissements (surtout l'API
`egui::Id::new` dépréciée). Pour durcir la CI :

1. PR `chore/fmt` : `cargo fmt` sur tout le dépôt, seule dans sa PR (fait, avec `rustfmt.toml`) ;
2. PR(s) `chore/clippy` : corriger les avertissements ;
3. dans `ci.yml`, retirer `continue-on-error: true` de la tâche `qualite`, passer clippy en `-- -D warnings`
   et l'ajouter aux vérifications obligatoires ci-dessous.

## Protection de `main`

À régler une fois par le mainteneur (**Settings > Rules > Rulesets**, ou **Settings > Branches**) :

- Pull request obligatoire avant fusion, **1 approbation**, approbations annulées si de nouveaux commits arrivent,
  relecture des propriétaires du code (`.github/CODEOWNERS`).
- Vérifications obligatoires : `Linux (build + tests)`, `Windows (CheckMate.exe)` ; branche à jour avant fusion.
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
  "required_status_checks": { "strict": true, "contexts": ["Linux (build + tests)", "Windows (CheckMate.exe)"] },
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
faire en commentaire) et repassez à 1 quand d'autres personnes contribuent.
