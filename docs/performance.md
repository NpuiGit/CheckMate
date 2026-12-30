# Performance

CheckMate has to stay fast: startup, browsing, opening a media, caching, scrubbing, playback. Every feature has a
cost; this page explains how to **measure** it and how CI **catches regressions**.

Three tools, from the most to the least controlled:

| Tool | What for | Where |
|---|---|---|
| `checkmate --perf` | benchmarks of the real code on synthetic media, base vs branch comparison | dev machine, CI (**Perf** job) |
| Startup log | real startup time, with a window and a GPU | `checkmate.log` of any installation |
| Cache > Speed diagnostic | network / decoding bottleneck on the user's real media | in the application (see [usage.md](usage.md)) |

## The `--perf` harness

```bash
cargo build --release
./target/release/checkmate --perf list                       # scenarios, margins, what they cover
./target/release/checkmate --perf run --out main.json        # everything (about 1 min 10 s)
./target/release/checkmate --perf run --quick --filter decode/  # a family, shorter runs
```

It runs the real code without a window or GPU (`src/perf/`):

- **media are generated** on the fly in a temporary folder, the same bytes for every build: HD EXRs (ZIP, PIZ,
  DWAA, uncompressed, RGB, float, 13-channel with AOVs, Cryptomatte with 4 ranks and a 144-object manifest), PNG 8/16-bit, JPEG, TIFF 16-bit, a 48-frame EXR
  sequence, and a project tree of 24 shots × 3 departments × 3 versions × 100 frames (21,600 files);
- the measured `App` is the real one (`App::new`, `ui::draw`) fed by a headless egui context and tessellated,
  as eframe does each frame;
- **user data are isolated**: settings, session and annotations go to the temporary folder (no update check,
  English, 4 GB cache). Your own `%APPDATA%\CheckMate` is not touched.

Each scenario runs once to warm up, then repeatedly for a time budget (at least 5 runs, 3 with `--quick`). The
result is the **median** time per run, with the minimum, the noise (median absolute deviation, in %) and derived
values (images/s, megapixels/s).

### Scenarios

| Family | Measures |
|---|---|
| `startup/` | a process started like CheckMate (fonts, style, `App::new`, first frame), alone and with a project root until the shot list is read |
| `scan/` | shot list, scan of every shot (departments, versions), a 2000-file folder grouped into sequences, media opening (headers) |
| `decode/` | one HD frame per format, **one core** (what each cache reader does); `exr-zip-mt` uses all cores (frame displayed on demand); `exr-crypto` / `exr-crypto-select` decode a Cryptomatte view, without and with a selection |
| `color/` | 8-bit cache display conversion (ACES 2.0 SDR), video YUV 4:2:0 to RGBA |
| `cache/` | the real `FrameCache` and its readers: 48 EXR frames from disk (float and 8-bit cache), one frame on demand (scrubbing) |
| `movie/` | the app on an HD movie with distant keyframes: caching it whole, jumping to 90 % right after opening, time between two images shown while the timeline is dragged (skipped without ffmpeg) |
| `export/` | video export: one HD frame rendered in 16 bits at full and half size (all cores), 16 EXR frames to ProRes from reading to encoding, and the same number of frames from an Assemble edit of 4 shots (`edit`) (skipped without ffmpeg); review PDF of 8 notes |
| `ui/` | interface frame (empty, browser with 8 shots expanded, clip shown, next frame, playing), opening a sequence until its first frame is ready; `assemble-step` and `assemble-playback`: the same in Assemble, with an edit of 40 shots |

Not measured: the GPU side (texture upload, wgpu rendering, presentation), sound,
network shares (the files are local and in the OS cache after the warm-up). The startup scenarios have no
window: the startup log below gives the real figure.

### Comparing two builds

Measure the base and the branch **on the same machine**, alternating, then compare:

```bash
git switch main && cargo build --release && cp target/release/checkmate /tmp/cm-base
git switch my-branch && cargo build --release && cp target/release/checkmate /tmp/cm-head
for i in 1 2 3; do
  /tmp/cm-base --perf run --quick --label main --out base-$i.json
  /tmp/cm-head --perf run --quick --label my-branch --out head-$i.json
done
/tmp/cm-head --perf compare --base base-*.json --head head-*.json
```

`compare` takes the best median of each scenario over the runs of each build (a run disturbed by another
program only gets slower), then prints a Markdown table: base, head, change, margin. A slowdown counts as a
**regression** when it exceeds the scenario's noise margin (15 % for single-core work, 20 % for interface frames,
25 % for threads, processes and disk) and 0.02 ms. Smaller changes still show in the table: they are the cost of
the change. `--fail` makes `compare` exit with code 3 on regression; `--md <file>` also writes the table. Without
`--base`, it prints the results of one build.

Close every heavy program while measuring, and keep the laptop on mains power.

### Reference figures

Linux x86-64, 4 CPUs (cloud container), `--release`, December 2026, after 0.10.1. For orders of magnitude
only: compare builds on one machine, never figures between machines.

| Scenario | Median | |
|---|---:|---|
| `startup/process` | 370 ms | no window, no GPU |
| `decode/exr-zip` | 37 ms | ≈ 27 frames/s per core |
| `decode/exr-piz` / `exr-dwaa` / `exr-none` | 37 / 24 / 6.2 ms | |
| `decode/exr-zip-f32` | 110 ms | float EXR: 3× a half EXR |
| `decode/exr-zip-aov` | 90 ms | one AOV of a 13-channel file: 2.5× the whole RGBA file |
| `color/bake-rgba` | 64 ms | 8-bit cache conversion, one core: more than the decoding |
| `cache/fill` / `cache/fill-8bit` | 0.65 / 1.6 s | 48 frames: 74 / 30 frames/s |
| `cache/seek` | 16 ms | |
| `ui/frame-clip`, `ui/playback` | 0.2 ms | CPU side of an interface frame |
| `scan/shots` | 10 ms | 216 versions, local disk |
| `export/review` | 0.7 s | review PDF of 8 notes |

## In CI: the Perf job

`.github/workflows/perf.yml`. On a PR it is **opt-in**: it runs when a person adds the **`perf`** label, then
again on each new push while the label stays. Add it to a PR that touches a hot path (or that you suspect).

1. builds the PR with the `ci` profile (release without LTO);
2. takes as the base the binary kept by the last Perf run on `main` (a PR is checked out merged into the latest
   `main`, so that is its base): `main` isn't rebuilt. If none is available (expired, or `main` never
   measured), it builds the PR base;
3. runs `--perf run --quick` 3 times for each, alternating base and head on the same runner;
4. compares them: the table goes to the **job summary**, the JSON results to the `perf-<commit>` artifact;
5. **fails** on a regression beyond the margins.

On each push to `main` that changes code that can affect speed (`src/` except translations, `assets/`,
`build.rs`, `Cargo.toml`/`Cargo.lock`, the workflow), it measures `main` alone and keeps for 90 days the results
(`perf-<commit>` artifact: the history of CheckMate's speed) and the binary (`perf-bin` artifact: the base of the
next PR runs). It can also be run by hand from *Actions > Perf*.

On a PR it takes about 5 minutes: one build (about 2 minutes with the cache) and the benchmarks (about
3 minutes). It runs alongside CI and isn't a required check, so it never holds up a merge. CI runners are shared
machines, so a lone red line close to its margin can be noise. **Re-run the job** to confirm before looking for
the cause.

**Accepted cost**: a feature that has to do more work can make a scenario slower on purpose. A person then adds
the **`perf-ok`** label to the PR and re-runs the job: it still shows the table but doesn't fail. Say why in the
PR. Create both labels once with `.github/labels.sh`.

## Startup log

CheckMate writes its startup times to `checkmate.log` (`%APPDATA%\CheckMate\`), with the real window and GPU:

```
… [INFO] checkmate: startup: window and app ready at <ms> ms
… [INFO] checkmate: startup: first frame at <ms> ms
```

"Window and app ready": process start to the end of `App::new` (window, wgpu device, fonts, settings, color
config). "First frame": the first interface frame drawn. Ask a user for these two lines when the application
feels slow to open on their machine.

## Adding a scenario

1. Add a line to `TABLE` in `src/perf/scenarios.rs`: name `<family>/<what>`, noise margin, description.
2. Measure it in its family's function (`decode`, `cache`, `ui`…) with `r.measure(find("…"), budget, iter, extra)`:
   `iter` returns the duration of the measured part only (setup excluded, see `timed`).
3. New media: generate them in `src/perf/fixtures.rs`, deterministically (no clock, no random seed).
4. If an existing scenario or its media change so much that old results mean something else, bump
   `HARNESS_VERSION` (`src/perf/mod.rs`): the comparison then warns that base and head differ.
5. Update the tables of this page.

A feature with a cost of its own (new decoding path, new overlay, per-frame computation) deserves its scenario in
the same PR: its cost is then known, and protected from then on.
