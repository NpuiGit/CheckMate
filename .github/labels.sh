#!/usr/bin/env bash
# Create or update the issue labels. Run once by a person with write access: ./.github/labels.sh
set -euo pipefail
l() { gh label create "$1" --color "$2" --description "$3" --force; }
l enhancement  a2eeef "Feature to implement"
l idea         d4c5f9 "Open idea, or a better tool to consider"
l bug          d73a4a "Something does not work"
l tech-debt    fbca04 "Cleanup, refactor, dependency"
l "good first issue" 7057ff "Small and well scoped"
l blocked      b60205 "Waiting on something else"
l color        c5def5 "OCIO, ACES, color pipeline"
l formats      c5def5 "EXR, QuickTime, codecs"
l audio        c5def5 "Audio playback"
l ui           c5def5 "Interface"
l export       c5def5 "Export"
l windows      c5def5 "Windows-specific"
l perf         5319e7 "Run the Perf job: benchmarks compared with main"
l perf-ok      0e8a16 "Performance cost accepted: the Perf job does not fail on it"
