# CI / CD

## Workflows

| File | Trigger | What it does |
|---|---|---|
| `.github/workflows/ci.yml` | every PR; push to `main` that changes `Cargo.lock` or `ci.yml`; manual | one **CI** job: format, clippy (Linux and Windows), tests; on demand, the Windows exe |
| `.github/workflows/release.yml` | `vX.Y.Z` tag (or `vX.Y.Z-beta.N`: pre-release), manual | publishes the Release (see [releasing.md](releasing.md)) |
| `.github/workflows/dev-build.yml` | PR with the `dev-build` label (every push), PR closed | Windows dev build of the PR, launched from CheckMate (see below) |
| `.github/dependabot.yml` | monthly | update PRs for actions and Rust dependencies |

### The CI job

A single job, about **1 minute** with the cache, in this order:

1. `cargo fmt --check` (settings in `rustfmt.toml`);
2. `cargo clippy --locked --all-targets -- -D warnings`: no warning allowed; lints disabled for the whole repo are
   in `[lints.clippy]` of `Cargo.toml`;
3. the same with `--target x86_64-pc-windows-gnu`: checks the `#[cfg(windows)]` code **without installing
   MinGW** (clippy doesn't link);
4. `cargo test --locked`.

`--locked`: a PR that adds a dependency must also commit `Cargo.lock`.

Everything runs on a **pinned Rust version** (`RUST_VERSION` at the top of `ci.yml`): a new Rust release brings
new lints and must not break `main`. To bump it: change `RUST_VERSION`, run
`cargo +<version> clippy --all-targets -- -D warnings`, fix, all in a `chore/` PR.

Same check locally, before pushing:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo clippy --all-targets --target x86_64-pc-windows-gnu -- -D warnings && cargo test
```

(once: `rustup target add x86_64-pc-windows-gnu`; MinGW isn't needed.)

### Windows exe for testing

It's no longer built on every PR (installing MinGW with `apt-get` sometimes took over 20 minutes).
To get it: **Actions > CI > Run workflow**, pick the branch. The **Windows exe** job builds `CheckMate.exe`
(`ci` profile: like `release`, without LTO), attaches it as artifact `CheckMate-exe-<commit>` for 7 days (to drop
in place of `CheckMate.exe` in an installation) and checks that the installer script compiles. The Release
always builds the full exe.

### PR dev builds

To try a PR in CheckMate before merging it: give it the **`dev-build`** label (create it once in the repo). The
**Dev build** workflow then builds the branch's Windows exe (the branch commit, not its merge with `main`) when
labeled and on every push. The **Publish the dev build** job then puts it in the **`dev-builds`** GitHub
pre-release (created on the first build, never marked "Latest"): file `checkmate-dev-pr<N>.zip` (`checkmate.exe` +
`dev-build.json`), labeled "branch @ commit". Each build replaces the file; when the PR closes, it is deleted.
Without the label, nothing is built.

The build job (PR code) only has read access; only the publish job, which runs no PR code, can write to the repo.
A PR from a fork doesn't get that right: it has no dev build. The `dev-builds` tag doesn't start with `v`: it
doesn't trigger the Release workflow, and CheckMate never offers it as an update.

In CheckMate, **Help > Dev builds…** reads this pre-release (public API, no token), lists its builds (one row per
PR: branch, commit, date), downloads them to `%LOCALAPPDATA%\CheckMate\dev\pr<N>\` and launches them **next to**
the installed version, with its ffmpeg (`CHECKMATE_FFMPEG_DIR` variable). The build knows its branch, commit and PR
(`CHECKMATE_DEV_BRANCH`, `CHECKMATE_DEV_SHA`, `CHECKMATE_DEV_PR`, read at compile time) and shows them in its
title. Downloads go, like updates, through `github.com` then release file storage (`*.githubusercontent.com`).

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
- **`main`**: only when `Cargo.lock` or `ci.yml` changes, to rewrite the cache. The code was already checked by
  the PR; a CheckMate version bump doesn't change the cache key (`rust-cache` ignores it).
- **Release**: its own exe build, nothing more.

For one version: the feature PR (1 CI), the version PR (nothing), merges to `main` (nothing, unless a new
dependency), the tag (the Release).

## `main` protection

Set up for a small team (2 or 3 people) that wants to iterate fast. Configured once by the maintainer
(**Settings > Branches**):

- Pull request required before merging, **no required approval**: ask for a review when it's useful; it doesn't
  block every fix.
- A single required check: **`CI`**. Branch **not** required to be up to date before merging (no cascade of
  "Update branch" + new CI when several PRs merge the same day): CI on `main` catches the rare case where two PRs
  that pass separately don't pass together.
- Linear history; force-push and deletion forbidden.

Repository settings (**Settings > General > Pull Requests**):

- allow only **Squash merging** (PR title and description as message);
- **Automatically delete head branches**.

Same from the command line (run by the maintainer, with `gh` logged in):

```bash
gh api -X PATCH repos/NpuiGit/CheckMate -F allow_squash_merge=true -F allow_merge_commit=false -F allow_rebase_merge=false -F delete_branch_on_merge=true -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY
```

```bash
gh api -X PUT repos/NpuiGit/CheckMate/branches/main/protection --input - <<'EOF'
{
  "required_status_checks": { "strict": false, "contexts": ["CI"] },
  "enforce_admins": false,
  "required_pull_request_reviews": { "required_approving_review_count": 0 },
  "restrictions": null,
  "required_linear_history": true,
  "allow_force_pushes": false,
  "allow_deletions": false
}
EOF
```

An agent driven live by the maintainer can merge on request; protection applies to it as to a human.
