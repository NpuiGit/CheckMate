# Branches et règles

## Vue d'ensemble

```
main ──●────────●──────────●────────●──── (toujours compilable, protégée)
        \      / \        /  ▲       ▲
         feat/…   fix/…  /   │tag    │tag
                 docs/…      v0.4.11 v0.4.12
```

Un seul tronc, `main`, et des branches courtes qui y reviennent par pull request. Pas de branche `develop` ni de
branche de release : une version est un **tag** `vX.Y.Z` posé sur un commit de `main`.

## `main`

- Toujours compilable et livrable : la CI doit y être verte.
- **Aucun push direct**, même pour le mainteneur : tout passe par une PR.
- **1 approbation** obligatoire, par quelqu'un d'autre que l'auteur : Paul approuve les PR de Npui (et celles
  des agents, ouvertes avec le compte de Npui), Npui celles de Paul.
- CI verte et branche à jour avec `main` avant la fusion.
- Pas de force-push, pas de suppression.
- Historique linéaire : les PR sont fusionnées en **squash** (un commit par PR, titre de la PR comme message).

Ces règles sont imposées par les rulesets décrits dans [ci-cd.md](ci-cd.md#protection-de-main-et-des-tags).

## Branches de travail

Créées depuis `main` à jour, nommées `<type>/<sujet-court>` **en anglais**, en minuscules et tirets :

| Préfixe | Usage | Exemple |
|---|---|---|
| `feat/` | nouvelle fonction visible | `feat/export-prores-alpha` |
| `fix/` | correction de bug | `fix/crash-tiff-16bits` |
| `perf/` | performance, mémoire | `perf/cache-exr-rgb` |
| `refactor/` | restructuration sans changement visible | `refactor/split-ui-rs` |
| `docs/` | documentation seule | `docs/pipeline-guide` |
| `ci/` | workflows, packaging, Release | `ci/cache-windows` |
| `chore/` | dépendances, formatage, ménage | `chore/fmt`, `chore/egui-0.39` |

Règles :

- **Mêmes noms pour les humains et les agents IA.** Pas de nom généré (`claude/eloquent-davinci-9dp9s5`,
  `codex/…`) : le nom dit ce que fait la branche. Si le nom pris existe déjà, ajoutez un suffixe (`-2`).
- **Un sujet par branche** et par PR. Une découverte hors sujet devient une autre branche, ou une issue.
- Branches courtes : quelques jours. Si `main` avance, intégrez-le (`git merge origin/main`) plutôt que de
  réécrire une branche déjà poussée et partagée.
- Pas de force-push sur une branche dont la PR est en relecture, sauf accord de la personne qui relit.
- La branche est supprimée après la fusion (réglage automatique du dépôt).
- La fusion est faite par le mainteneur, ou par un agent sous son contrôle direct qui en a reçu la demande
  explicite (conditions dans [AGENTS.md](../AGENTS.md#fusion-et-publication--seulement-sous-contrôle-direct)).

## Commits

- En français, à l'impératif ou au nominal, première ligne de 72 caractères au plus :
  `Export : cadence 23.976 écrite en 24000/1001`.
- Le corps explique le *pourquoi* quand il n'est pas évident.
- Comme les PR sont fusionnées en squash, c'est surtout le **titre de la PR** qui compte : même style.

## Tags et versions

- `vX.Y.Z`, identique à `version` dans `Cargo.toml`, posé uniquement sur `main`.
- Posés **uniquement par le mainteneur ou un collaborateur chargé des versions** (Paul), ou par un agent piloté
  en direct par l'un d'eux qui le demande explicitement (jamais dans une PR ni par un agent autonome) : ils
  déclenchent la Release.
- Protégés par un ruleset : seuls le mainteneur (admin) et le workflow Release peuvent créer un tag `v*` ; un
  collaborateur passe donc par **Actions > Release > Run workflow**. Personne ne déplace ni ne supprime un tag
  publié.
- Correctif urgent : branche `fix/…` → PR vers `main` → version `X.Y.Z+1`. Pas de branche de maintenance pour
  les anciennes versions.

Voir [publication.md](publication.md).
