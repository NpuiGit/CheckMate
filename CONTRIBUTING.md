# Contribuer à CheckMate

Merci de proposer vos modifications par **pull request** : `main` n'accepte pas de push direct.
Vous êtes un agent IA ? Lisez aussi [AGENTS.md](AGENTS.md).

## En bref

1. Partez de `main` à jour et créez une branche `<type>/<sujet>` : `feat/…`, `fix/…`, `perf/…`, `refactor/…`,
   `docs/…`, `ci/…`, `chore/…` (voir [docs/branches.md](docs/branches.md)).
2. Codez, puis vérifiez :

   ```bash
   cargo build --release && cargo test
   ```

   et, si possible, la compilation Windows (sinon la CI s'en charge) :

   ```bash
   WINDRES=x86_64-w64-mingw32-windres cargo build --release --target x86_64-pc-windows-gnu
   ```

3. **Textes de l'interface** : écrits en français dans le code, traduction anglaise dans `src/i18n/en/<zone>.rs`
   (la table de la zone qui affiche le texte, `general.rs` s'il sert à plusieurs zones).
   Les noms internes (types, fonctions, variables, fichiers de code, clés de réglages, options de ligne de
   commande) sont en **anglais** ; commentaires et documentation en français.
4. **Modification visible** : une ligne sous `## [Non publié]` dans [CHANGELOG.md](CHANGELOG.md), dans le style
   des versions précédentes (en français, mot-clé en gras, du point de vue de l'utilisateur). Mettez aussi à
   jour [docs/utilisation.md](docs/utilisation.md) si un raccourci ou un comportement change.
5. Ouvrez la PR vers `main` en remplissant le modèle ; joignez une capture si l'interface change.

## Relecture et fusion

- **1 approbation obligatoire** par une personne qui a les droits d'écriture et n'est pas l'auteur de la PR
  (Npui ou Paul) ; un nouveau commit l'annule. La relecture est demandée automatiquement (`.github/CODEOWNERS`).
- La branche doit être à jour avec `main` avant la fusion (bouton « Update branch »).
- La CI doit être verte : format, clippy Linux et Windows, tests, en une minute environ (voir
  [docs/ci-cd.md](docs/ci-cd.md)). Pour tester l'exe Windows d'une branche : **Actions > CI > Run workflow**.
- Fusion en **squash** : le titre de la PR devient le message du commit, soignez-le.
- La fusion est faite par le mainteneur, ou par un agent qu'il pilote en direct et à qui il le demande
  explicitement (voir [AGENTS.md](AGENTS.md#fusion-et-publication--seulement-sous-contrôle-direct)).

## Ce qu'on ne fait pas dans une PR

- Changer `version` dans `Cargo.toml`, poser un tag, publier une Release : c'est le mainteneur (ou Paul) qui
  publie, lui-même ou par un agent sous son contrôle direct (voir [docs/publication.md](docs/publication.md)).
- Mélanger plusieurs sujets, ou changer les règles de formatage (`rustfmt.toml`) dans une PR fonctionnelle.
- Committer des binaires (`*.exe`, `*.dll`, `*.zip`, dossier `ffmpeg/`) ou des médias de projet.

## Pour aller plus loin

- [docs/developpement.md](docs/developpement.md) : compiler, architecture du code, données utilisateur.
- [docs/branches.md](docs/branches.md) : branches, commits, tags.
