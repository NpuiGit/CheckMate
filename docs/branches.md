# Branches and rules

## Overview

```
main ──●────────●──────────●────────●──── (always buildable, protected)
        \      / \        /  ▲       ▲
         feat/…   fix/…  /   │tag    │tag
                 docs/…      v0.4.11 v0.4.12
```

One trunk, `main`, and short-lived branches that come back to it through pull requests. No `develop` branch and
no release branch: a version is a `vX.Y.Z` **tag** on a `main` commit.

## `main`

- Always buildable and shippable: CI must be green there.
- **No direct push**, not even by the maintainer: everything goes through a PR.
- No required approval: Npui or Paul can merge any PR without waiting for the other; review is recommended.
- Green CI and a branch up to date with `main` before merging.
- No force-push, no deletion.
- Linear history: PRs are **squash**-merged (one commit per PR, PR title as message).

These rules are enforced by the rulesets described in [ci-cd.md](ci-cd.md#main-and-tag-protection).

## Work branches

Created from an up-to-date `main`, named `<type>/<short-topic>` **in English**, lowercase with hyphens:

| Prefix | Use | Example |
|---|---|---|
| `feat/` | new visible feature | `feat/export-prores-alpha` |
| `fix/` | bug fix | `fix/crash-tiff-16bits` |
| `perf/` | performance, memory | `perf/cache-exr-rgb` |
| `refactor/` | restructuring with no visible change | `refactor/split-ui-rs` |
| `docs/` | documentation only | `docs/pipeline-guide` |
| `ci/` | workflows, packaging, Release | `ci/cache-windows` |
| `chore/` | dependencies, formatting, cleanup | `chore/fmt`, `chore/egui-0.39` |

Rules:

- **Same names for humans and AI agents.** No generated names (`claude/eloquent-davinci-9dp9s5`, `codex/…`): the
  name says what the branch does. If the name is taken, add a suffix (`-2`).
- **One topic per branch** and per PR. An off-topic finding becomes another branch, or an [issue](../CONTRIBUTING.md#issues-todo-and-ideas).
- **Few PRs per task**: an issue or task fits in one PR, two at most; don't split its steps (refactor, feature,
  tests, docs) into separate PRs.
- Short-lived branches: a few days. If `main` moves on, merge it in (`git merge origin/main`) rather than
  rewriting a branch that's already pushed and shared.
- No force-push on a branch whose PR is under review, unless the reviewer agrees.
- The branch is deleted after merging (automatic repo setting).
- Merging is done by the maintainer, or by an agent under their direct control that was explicitly asked to
  (conditions in [AGENTS.md](../AGENTS.md#merge-and-release-only-under-direct-control)).

## Commits

- In English, imperative mood, first line of 72 characters at most:
  `Export: write 23.976 frame rate as 24000/1001`.
- The body explains the *why* when it isn't obvious.
- Since PRs are squash-merged, the **PR title** is what matters most: same style.

## Tags and versions

- `vX.Y.Z`, identical to `version` in `Cargo.toml`, only on `main`.
- Set **only by the maintainer or a collaborator in charge of releases** (Paul), or by an agent one of them drives
  live and explicitly asks to (never in a PR nor by an autonomous agent): they trigger the Release.
- Protected by a ruleset: nobody but the maintainer (admin) can move or delete a published `v*` tag; anyone
  with write access (and the Release workflow) can create one.
- Urgent fix: `fix/…` branch → PR to `main` → version `X.Y.Z+1`. No maintenance branch for old versions.

See [releasing.md](releasing.md).
