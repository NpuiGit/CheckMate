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

3. **Textes de l'interface** : écrits en français dans le code, traduction anglaise dans `src/i18n_en.rs`.
4. **Modification visible** : une ligne sous `## [Non publié]` dans [CHANGELOG.md](CHANGELOG.md), dans le style
   des versions précédentes (en français, mot-clé en gras, du point de vue de l'utilisateur). Mettez aussi à
   jour [docs/utilisation.md](docs/utilisation.md) si un raccourci ou un comportement change.
5. Ouvrez la PR vers `main` en remplissant le modèle ; joignez une capture si l'interface change.

## Relecture et fusion

- Chaque PR est relue et approuvée par le mainteneur (Npui), ou relue par un agent à sa demande, avant fusion.
- La CI doit être verte : compilation et tests Linux, compilation de `CheckMate.exe` (voir [docs/ci-cd.md](docs/ci-cd.md)).
  L'exe de la PR est téléchargeable dans les artefacts de la CI pour la tester.
- Fusion en **squash** : le titre de la PR devient le message du commit, soignez-le.
- La fusion est faite par le mainteneur, ou par un agent qu'il pilote en direct et à qui il le demande
  explicitement (voir [AGENTS.md](AGENTS.md#fusion-et-publication--seulement-sous-contrôle-direct)).

## Ce qu'on ne fait pas dans une PR

- Changer `version` dans `Cargo.toml`, poser un tag, publier une Release : c'est le mainteneur qui publie, lui-même
  ou par un agent sous son contrôle direct (voir [docs/publication.md](docs/publication.md)).
- Mélanger plusieurs sujets, ou changer les règles de formatage (`rustfmt.toml`) dans une PR fonctionnelle.
- Committer des binaires (`*.exe`, `*.dll`, `*.zip`, dossier `ffmpeg/`) ou des médias de projet.

## Pour aller plus loin

- [docs/developpement.md](docs/developpement.md) : compiler, architecture du code, données utilisateur.
- [docs/branches.md](docs/branches.md) : branches, commits, tags.
