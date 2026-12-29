# CI / CD

## Workflows

| File | Trigger | What it does |
|---|---|---|
| `.github/workflows/ci.yml` | every PR; push to `main` that changes `Cargo.lock` or `ci.yml`; manual | one **CI** job: format, clippy (Linux and Windows), tests; on demand, the Windows exe |
| `.github/workflows/perf.yml` | PR with the `perf` label (opt-in); push to `main` that changes `src/` (not `i18n/`), `assets/`, `build.rs`, `Cargo.*` or `perf.yml`; manual | **Perf** job: benchmarks of the PR against its base, table in the job summary (see [performance.md](performance.md#in-ci-the-perf-job)) |
| `.github/workflows/release.yml` | `vX.Y.Z` tag (or `vX.Y.Z-beta.N`: pre-release), manual | publishes the Release (see [releasing.md](releasing.md)) |
| `.github/workflows/dev-build.yml` | push to `main` that changes the code (`src/`, `assets/`, `native/`, `build.rs`, `Cargo.*`, `dev-build.yml`); PR with the `dev-build` label (every push); PR closed; manual | Windows dev build of `main` and of the PR, launched from CheckMate (see below) |
| `.github/workflows/audit.yml` | every Monday; PR that changes `Cargo.lock` or `audit.yml`; manual | **Dependency audit** job: `cargo audit` against the RustSec advisories (see below) |
| `.github/dependabot.yml` | monthly | update PRs for actions and Rust dependencies (Rust: minor / patch only, breaking upgrades by hand) |

### The CI job

A single job, about **1 minute** with the cache, in this order:

1. `cargo fmt --check` (settings in `rustfmt.toml`);
2. `cargo clippy --locked --all-targets -- -D warnings`: no warning allowed; lints disabled for the whole repo are
   in `[lints.clippy]` of `Cargo.toml`;
3. the same with `--target x86_64-pc-windows-gnu`: checks the `#[cfg(windows)]` code with only the MinGW
   C compiler (`gcc-mingw-w64-x86-64`, for mimalloc's C sources; installed without `apt-get update`): clippy
   doesn't link, and `build.rs` skips building OpenColorIO under clippy;
4. `cargo test --locked`.

`--locked`: a PR that adds a dependency must also commit `Cargo.lock`. The Release builds with `--locked` too, so the
first step also checks that `Cargo.toml` and `Cargo.lock` give the same CheckMate version, even on a version PR.

OpenColorIO, built by `build.rs` (see [development.md](development.md#color)), is kept in
`~/.cache/checkmate-ocio` (`CHECKMATE_OCIO_CACHE` variable) with its own `actions/cache`, keyed on `build.rs`:
about 2 extra minutes only when `build.rs` changes. Jobs that build the Windows exe (Windows exe, Dev build,
Release) also install `g++-mingw-w64-x86-64`.

Every build (CI, on-demand Windows exe, dev builds, Perf, Release) runs on the same **pinned Rust version**
(`RUST_VERSION` at the top of each workflow): a new Rust release brings new lints and must not break `main`, and the
published exe is built with the version that ran the tests. To bump it: change `RUST_VERSION` in the four workflows
(`ci.yml`, `dev-build.yml`, `perf.yml`, `release.yml`), run
`cargo +<version> clippy --all-targets -- -D warnings`, fix, all in a `chore/` PR.

Same check locally, before pushing:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo clippy --all-targets --target x86_64-pc-windows-gnu -- -D warnings && cargo test
```

(once: `rustup target add x86_64-pc-windows-gnu` and the MinGW C compiler, `gcc-mingw-w64-x86-64` on Debian/Ubuntu, for mimalloc.)

### Windows exe for testing

It's no longer built on every PR (installing MinGW with `apt-get` sometimes took over 20 minutes).
To get it: **Actions > CI > Run workflow**, pick the branch. The **Windows exe** job builds `CheckMate.exe`
(`ci` profile: like `release`, without LTO), attaches it as artifact `CheckMate-exe-<commit>` for 7 days (to drop
in place of `CheckMate.exe` in an installation) and checks that the installer script compiles. The Release
always builds the full exe.

### PR dev builds

**main**: every push to `main` that changes the code (`src/`, `assets/`, `native/`, `build.rs`, `Cargo.*` or
`dev-build.yml`; a docs-only merge keeps the previous build) builds its Windows exe and publishes it as
`checkmate-dev-main.zip` in the same **`dev-builds`** pre-release, labeled "main @ commit": the latest `main` is
always available, first in CheckMate's list, without a label. A newer push cancels a running `main` build (the
newest commit wins). **Actions > Dev build > Run workflow** on `main` republishes it by hand.

To try a PR in CheckMate before merging it: give it the **`dev-build`** label (create it once in the repo). The
**Dev build** workflow then builds the branch's Windows exe (the branch commit, not its merge with `main`) when
labeled and on every push. The **Publish the dev build** job then puts it in the **`dev-builds`** GitHub
pre-release (created on the first build, never marked "Latest"): file `checkmate-dev-pr<N>.zip` (`checkmate.exe` +
`dev-build.json`), labeled "branch @ commit". Each build replaces the file; when the PR closes, it is deleted.
A new push cancels the PR's running build (closing the PR too); adding another label (e.g. `perf`) doesn't.
Without the label, nothing is built.
No PR gets the label by default: a person adds it by hand when they want to try the PR, or asks an agent to
(agents never add it on their own, see [AGENTS.md](../AGENTS.md)).

**Speed**: a PR can only read the cache of `main`, never another PR's. The `main` build above also writes that
cache (when `Cargo.lock` changed): a PR dev build then only recompiles CheckMate itself. The Rust version is pinned (`RUST_VERSION`, same as `ci.yml`, bump both
by hand) because the cache key contains it. MinGW is installed without `apt-get update` (run only if the install
fails).

The build job (PR code) only has read access; only the publish job, which runs no PR code, can write to the repo.
A PR from a fork doesn't get that right: it has no dev build. The `dev-builds` tag doesn't start with `v`: it
doesn't trigger the Release workflow, and CheckMate never offers it as an update.

In CheckMate, **Help > Dev builds…** reads this pre-release (public API, no token), lists its builds (`main` first,
then one row per PR: branch, commit, date), downloads them to `%LOCALAPPDATA%\CheckMate\dev\main\` or
`…\dev\pr<N>\` and launches them **next to**
the installed version, with its ffmpeg (`CHECKMATE_FFMPEG_DIR` variable). The build knows its branch, commit and PR
(`CHECKMATE_DEV_BRANCH`, `CHECKMATE_DEV_SHA`, `CHECKMATE_DEV_PR`, empty for `main`, read at compile time) and shows them in its
title. Downloads go, like updates, through `github.com` then release file storage (`*.githubusercontent.com`).

### Perf job

Opt-in on PRs: runs when a person adds the `perf` label, then on each push while it stays. Builds the PR
(`ci` profile), takes as the base the binary kept by the last run on `main` (builds the PR base if there is none),
runs the headless benchmarks of each 3 times alternately on the same runner and compares them; fails on a slowdown
beyond the noise margins, unless the PR has the `perf-ok` label (read when the job compares: add it, then re-run
the job). On `main`, keeps the results and the binary 90 days as artifacts. Not a required check (shared runners
are noisy), so it never blocks a merge. Details: [performance.md](performance.md#in-ci-the-perf-job).

### Dependency audit

`cargo audit` compares `Cargo.lock` with the [RustSec](https://rustsec.org) advisories, every Monday and on PRs that
change `Cargo.lock`. It fails on a known vulnerability; unmaintained or yanked crates are only listed in the log. Not
a required check: a new advisory must not block unrelated PRs. When it fails: `cargo update -p <crate>` in a `chore/`
PR, or, if CheckMate isn't affected and no fix exists, `cargo audit --ignore <ID>` in `audit.yml` with the reason in a
comment. The tool's version and SHA-256 are pinned at the top of the workflow.

### Speed

- **Cache** `Swatinem/rust-cache`: `main` writes the cache read by every PR. A PR that changes `Cargo.lock`
  rebuilds its dependencies on its first push and writes its own cache, read by its later pushes (nothing is
  written when the restored cache already matched).
- **opt-level 0**: the project builds dependencies at opt-level 3 locally (`[profile.dev.package."*"]`) so the
  dev app stays smooth; CI sets it back to 0 (appended to `.cargo/config.toml` in the job). Tests take one
  second, a cold build is about 3× shorter, and clippy and the tests share build scripts and proc-macros.
- A new push on a PR cancels the running CI.
- No debug info (`CARGO_PROFILE_DEV_DEBUG=0`).
- No separate job per check: a single Rust install and a single cache.

### When CI runs (as rarely as possible)

- **PR**: always, but if it only touches docs (`*.md`, `docs/`) or only the `version = …` lines of
  `Cargo.toml` / `Cargo.lock` (`chore/version-X.Y.Z` PR), the first step detects it and skips the rest: a few
  seconds, and `CI` counts as passed for the required check (a `paths` filter on the trigger would leave it
  pending).
- **`main`**: CI only when `Cargo.lock` or `ci.yml` changes, to rewrite the cache; the `main` dev build (about as
  long as a PR dev build) on every merge that changes the code. The code was already checked by
  the PR; a CheckMate version bump doesn't change the cache key (`rust-cache` ignores it).
- **Release**: its own exe build, nothing more.

For one version: the feature PR (1 CI), the version PR (nothing), merges to `main` (the `main` dev build, plus CI if
a new dependency), the tag (the Release).

## `main` and tag protection

The repository is public: the rules are two GitHub **rulesets**, stored in [`.github/rulesets/`](../.github/rulesets/).
Change them there first (through a PR), then re-import them.

**`main`** ([main.json](../.github/rulesets/main.json)):

- pull request required, no direct push;
- **no required approval**: Npui or Paul (`paul-charp`) can merge any PR, including their own, without waiting
  for the other. GitHub never lets the author approve their own PR, and agents open PRs with Npui's account, so
  a required approval would make every agent PR wait for Paul. Review stays recommended and is requested
  automatically (`.github/CODEOWNERS`);
- required check: **`CI`** (format, Linux and Windows clippy, tests), and branch **up to date with `main`**
  before merging ("Update branch" button);
- **squash** merge only, linear history; force-push and deletion forbidden;
- bypass, for emergencies only (e.g. CI broken by an outside service): the repository **admin** role (Npui,
  owner), in "pull requests only" mode: they can merge a PR with red CI by ticking "Merge without waiting for
  requirements to be met", but cannot push to `main` directly. An agent never uses this bypass (see AGENTS.md).

**`v*` tags** ([tags.json](../.github/rulesets/tags.json)): moving, deleting and force-pushing a published tag
are forbidden except for the admin role (Npui). Creating a tag stays open to anyone with write access (Npui, Paul)
and to the Release workflow, which creates the tag on **Actions > Release > Run workflow** (see
[releasing.md](releasing.md)). A personal repository accepts neither a named account nor GitHub Actions in the
bypass list ("invalid actor" on import): restricting creation would block the Release workflow and Paul. To restrict
it, the repository would have to move to a (free) GitHub organization.

### Setup (once, by the maintainer)

1. **Settings > General > Pull Requests**: untick *Allow merge commits* and *Allow rebase merging*, keep *Allow
   squash merging* with *Default to pull request title and description*; tick *Always suggest updating pull
   request branches* and *Automatically delete head branches*.
2. **Settings > Rules > Rulesets > New ruleset > Import a ruleset**: import `.github/rulesets/main.json`, check it,
   **Create**. Repeat with `.github/rulesets/tags.json`.

Same from the command line (with `gh` logged in as the maintainer):

```bash
gh api -X PATCH repos/NpuiGit/CheckMate -F allow_squash_merge=true -F allow_merge_commit=false -F allow_rebase_merge=false -F delete_branch_on_merge=true -F allow_update_branch=true -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY
```

```bash
gh api -X POST repos/NpuiGit/CheckMate/rulesets --input .github/rulesets/main.json
gh api -X POST repos/NpuiGit/CheckMate/rulesets --input .github/rulesets/tags.json
```

An agent driven live by Npui or Paul can merge on request; the rules apply to it as to a human, bypass excluded.
