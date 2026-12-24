@AGENTS.md

## Claude Code specifics

- Cloud sessions propose a generated branch (`claude/<words>-<code>`): don't use or push to it; create
  `<type>/<topic>` from `origin/main` and `git push -u origin <branch>` (allowed by the maintainer).
- The cloud has no screen, real GPU or Windows: build and tests run, and the Linux build can be run and captured
  under Xvfb with software rendering (see [docs/development.md](docs/development.md#documentation-screenshots)).
  Sound, drag-out to Explorer, Windows behavior and real GPU speed can't be tried. Say so in the PR.
- PR review on request: comment only, never approve.
- Merging in the cloud: `gh pr merge` is refused; use
  `gh api -X PUT repos/NpuiGit/CheckMate/pulls/<n>/merge -f merge_method=squash` (conditions in AGENTS.md).
