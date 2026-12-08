<!-- Titre de la PR : en français, court, il devient le message du commit (fusion en squash).
     Ex. « Export : cadence 23.976 écrite en 24000/1001 ». -->

## Ce que change cette PR

<!-- Le problème ou la demande, et ce qui a été modifié. Lien vers l'issue s'il y en a une (Closes #…). -->

## Type

- [ ] Nouvelle fonction (`feat/`)
- [ ] Correction (`fix/`)
- [ ] Performance (`perf/`)
- [ ] Restructuration sans changement visible (`refactor/`)
- [ ] Documentation, CI, dépendances (`docs/`, `ci/`, `chore/`)

## Comment vérifier

<!-- Étapes pour tester dans CheckMate : média utilisé, menus, raccourcis…
     Exe Windows de la branche : Actions > CI > Run workflow, artefact « CheckMate-exe-… ». Captures bienvenues. -->

## Liste de contrôle

- [ ] La CI est verte
- [ ] Un seul sujet
- [ ] Textes de l'interface traduits dans `src/i18n/en/` (table de la zone)
- [ ] Ligne ajoutée sous « ## [Non publié] » dans `CHANGELOG.md` si la modification est visible
- [ ] Documentation à jour (`docs/utilisation.md`, raccourcis…) si le comportement change
- [ ] Pas de changement de version dans `Cargo.toml` (réservé à la publication)

<!-- PR ouverte par un agent IA : indiquer l'outil et la session, et ce qui n'a pas pu être testé
     (ex. pas de Windows ni de carte graphique dans l'environnement). -->
