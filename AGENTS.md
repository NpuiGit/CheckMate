# AGENTS.md

Instructions pour les agents IA (Claude Code, Codex, Copilot…) qui travaillent sur ce dépôt. Elles s'ajoutent à
[CONTRIBUTING.md](CONTRIBUTING.md) ; en cas de doute, demandez au mainteneur plutôt que de deviner.

## Le projet

CheckMate est un lecteur de vérification d'images et de vidéos pour la post-production (EXR, QuickTime,
couleur ACES, comparaison A / B), en Rust (egui + wgpu). La cible est **Windows** ; le code compile aussi sous
Linux pour le développement et la CI. Architecture : [docs/developpement.md](docs/developpement.md).

## Commandes

```bash
cargo build --release                 # compiler
cargo test                            # tests unitaires
cargo fmt                             # formater (vérifié par la CI)
cargo clippy --all-targets -- -D warnings   # aucun avertissement (vérifié par la CI)
WINDRES=x86_64-w64-mingw32-windres cargo build --release --target x86_64-pc-windows-gnu   # exe Windows
```

Une modification n'est terminée que si `cargo build`, `cargo test`, `cargo fmt --check` et clippy passent. Si le
code Windows (`#[cfg(windows)]`, `dragout.rs`, `audio.rs`…) change et que la cible Windows n'est pas installée,
dites-le dans la PR : la CI la compilera.

## Branches : règles strictes

- **Ne jamais pousser sur `main`**, ne jamais y fusionner, ne jamais approuver ni fusionner une PR.
- Travailler sur **une branche à soi**, nommée comme celles des humains : `<type>/<sujet-court>`
  (`feat/…`, `fix/…`, `docs/…`…, voir [docs/branches.md](docs/branches.md)).
- **Pas de nom de branche généré** : si l'outil impose un nom du genre `claude/eloquent-davinci-9dp9s5` ou
  `codex/…`, créez à la place une branche `<type>/<sujet>` depuis `origin/main` et travaillez-y (le mainteneur
  l'autorise par ce fichier). Vérifiez avant qu'elle n'existe pas déjà sur `origin` ; sinon ajoutez `-2`.
- **Jamais de force-push** ni de réécriture d'historique sur une branche que vous n'avez pas créée.
  Sur la vôtre, seulement si sa PR n'est pas en cours de relecture.
- Si `main` a avancé : `git merge origin/main` dans votre branche (pas de rebase d'une branche déjà poussée).
- **Ne pas poser de tag**, ne pas lancer le workflow Release, ne pas changer `version` dans `Cargo.toml`.
- Ne pas modifier les réglages du dépôt (protection de branche, secrets, webhooks) même si l'accès le permet.
- Ouvrir une PR seulement si on vous le demande ; la remplir avec le modèle `.github/pull_request_template.md`.

Détails : [docs/branches.md](docs/branches.md).

## Règles de code

- **Un sujet par branche.** Ce que vous remarquez en passant (bug, code mort, doc périmée) se signale, ne
  s'ajoute pas à la PR.
- **Langue** : commentaires, messages de commit, titres de PR et documentation en **français**.
- **Textes de l'interface** : en français dans le code, et leur traduction anglaise dans `src/i18n_en.rs`
  (la clé est le texte français exact). Un texte sans traduction est un oubli.
- **Formatage** : le code suit `rustfmt.toml` ; lancez `cargo fmt` avant de committer. Ne changez pas
  `rustfmt.toml` dans une PR fonctionnelle.
- **Interface fluide** : rien de bloquant sur le fil de l'interface (accès au serveur, ffprobe, décodage) ;
  passer par les tâches de fond existantes (`scanner.rs`, `cache.rs`).
- **Mémoire** : les images 4K sont lourdes ; ne pas garder plus profond que la source (voir le cache).
- **Données utilisateur** (`%APPDATA%\CheckMate\`) : ne pas casser le format des annotations, des réglages ni
  des profils pipeline ; prévoir une reprise des anciens fichiers.
- `assets/ocio_bake.bin` est généré : ne pas le modifier à la main.
- Pas de nouvelle dépendance sans le dire dans la PR ; committer `Cargo.lock` avec.
- Ne jamais committer de binaires (`*.exe`, `*.dll`, `*.zip`, `ffmpeg/`), de médias de projet ni de secrets.

## Documentation à tenir à jour

| Vous changez… | Mettez à jour… |
|---|---|
| quelque chose de visible pour l'utilisateur | `CHANGELOG.md`, section `## [Non publié]` |
| un raccourci, un menu, un comportement | `docs/utilisation.md` |
| la compilation, un module, l'architecture | `docs/developpement.md` |
| un workflow, le packaging | `docs/ci-cd.md`, `docs/publication.md` |
| les règles de contribution ou de branches | `CONTRIBUTING.md`, `docs/branches.md`, ce fichier |

## Commits et PR

- Messages en français, première ligne de 72 caractères au plus (ex. `Export : cadence 23.976 en 24000/1001`).
- Ajoutez les lignes d'attribution demandées par votre outil (`Co-Authored-By: …`).
- Dans la PR : ce qui a été testé et **ce qui ne l'a pas été** (pas d'écran, pas de Windows, pas de carte
  graphique, pas de médias réels…). Ne présentez jamais comme vérifié ce qui ne l'a pas été.
