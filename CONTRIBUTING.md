# Contributing to CheckMate

Please propose changes through **pull requests**: `main` doesn't accept direct pushes.
Are you an AI agent? Also read [AGENTS.md](AGENTS.md).

## In short

1. Start from an up-to-date `main` and create a `<type>/<topic>` branch: `feat/…`, `fix/…`, `perf/…`,
   `refactor/…`, `docs/…`, `ci/…`, `chore/…` (see [docs/branches.md](docs/branches.md)).
2. Code, then check:

   ```bash
   cargo build --release && cargo test
   ```

   and, if possible, the Windows build (otherwise CI does it):

   ```bash
   WINDRES=x86_64-w64-mingw32-windres cargo build --release --target x86_64-pc-windows-gnu
   ```

3. **Language**: code, comments, commit messages, PRs and documentation are in **English**.
   **Interface strings** are written in French in the code, with their English translation in
   `src/i18n/en/<area>.rs` (the table of the area that shows the string, `general.rs` if several areas use it).
4. **Visible change**: a line under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md), in the style of previous
   versions (bold keyword, from the user's point of view). Also update [docs/usage.md](docs/usage.md) and its
   French version [docs/usage.fr.md](docs/usage.fr.md) if a shortcut or behavior changes.
5. **Speed**: a change on decoding, the cache, color, scanning or per-frame interface code is measured before and
   after with `checkmate --perf` (see [docs/performance.md](docs/performance.md)); add the `perf` label to the
   PR to have the **Perf** CI job compare it with `main`.
6. Open the PR to `main` and fill in the template; attach a screenshot if the interface changes.

## Review and merge

- No required approval: Npui or Paul can merge any PR once CI is green. Review is requested automatically
  (`.github/CODEOWNERS`): ask for it when the PR deserves it.
- The branch must be up to date with `main` before merging ("Update branch" button).
- CI must be green: format, Linux and Windows clippy, tests, in about a minute (see
  [docs/ci-cd.md](docs/ci-cd.md)). A red **Perf** job is a slowdown to explain: re-run it to rule out noise, then
  fix it, or accept the cost with the `perf-ok` label (see [docs/performance.md](docs/performance.md)). To test a branch's Windows exe: **Actions > CI > Run workflow**.
- **Squash** merge: the PR title becomes the commit message, so make it a good one.
- Merging is done by the maintainer, or by an agent they drive live and explicitly ask to
  (see [AGENTS.md](AGENTS.md#merge-and-release-only-under-direct-control)).

## Issues, todo and ideas

GitHub Issues is the single place for the backlog: wanted features, todos, bugs, ideas and "a better tool
exists" suggestions. Pick a template (Feature / wanted, Idea / better tool, Bug) and check for an existing issue
first. Labels: type (`enhancement`, `idea`, `bug`, `tech-debt`), area (`color`, `formats`, `audio`, `ui`,
`export`, `windows`), status (`good first issue`, `blocked`); `.github/labels.sh` creates them. A PR links its
issue with `Closes #N`; agents also keep the issue's status, assignee and branch up to date (see
[AGENTS.md](AGENTS.md#issues-keep-status-in-sync)). Agents file an out-of-scope finding as an issue (when
asked) instead of adding it to a PR.

## Not in a PR

- Changing `version` in `Cargo.toml`, tagging, publishing a Release: the maintainer (or Paul) publishes, themselves or
  through an agent under their direct control (see [docs/releasing.md](docs/releasing.md)).
- Mixing several topics, or changing the formatting rules (`rustfmt.toml`) in a feature PR.
- Committing binaries (`*.exe`, `*.dll`, `*.zip`, `ffmpeg/` folder) or project media.

## Going further

- [docs/development.md](docs/development.md): building, code architecture, user data.
- [docs/branches.md](docs/branches.md): branches, commits, tags.
