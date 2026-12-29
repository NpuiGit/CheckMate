#!/usr/bin/env bash
# Assembles a version's Windows deliverables (used by .github/workflows/release.yml, can run locally).
#
#   packaging/assemble.sh X.Y.Z path/CheckMate.exe ffmpeg_folder
#   (X.Y.Z-beta.N for a pre-release)
#
# ffmpeg_folder: folder containing ffmpeg.exe, ffprobe.exe, their DLLs and LICENSE.txt
# (the bin\ folder of an FFmpeg-Builds build, with LICENSE.txt copied next to it).
#
# Produces, at the repository root:
#   dist/CheckMate/                installed contents
#   CheckMate_vX.Y.Z_Setup.exe     installer (NSIS: "nsis" package on Debian / Ubuntu)
set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage: $0 X.Y.Z path/CheckMate.exe ffmpeg_folder" >&2
  exit 2
fi
V=$1
EXE=$(realpath "$2")
FF=$(realpath "$3")
cd "$(dirname "$0")/.."

for f in "$FF/ffmpeg.exe" "$FF/ffprobe.exe"; do
  [ -f "$f" ] || { echo "missing $f" >&2; exit 1; }
done

D=dist/CheckMate
rm -rf dist
mkdir -p "$D/ffmpeg"
cp "$EXE" "$D/CheckMate.exe"
cp README.md README.fr.md CHANGELOG.md "$D/"
cp LICENSE "$D/LICENSE.txt"
# licenses of OpenColorIO and its dependencies, statically linked into the exe
cp packaging/third-party-licenses.txt "$D/"
mkdir -p "$D/docs"
cp docs/usage.md docs/usage.fr.md "$D/docs/"
cp -r packaging/examples "$D/examples"
cp "$FF"/*.exe "$FF"/*.dll "$D/ffmpeg/" 2>/dev/null || cp "$FF"/*.exe "$D/ffmpeg/"
cp "$FF/LICENSE.txt" "$D/ffmpeg/" 2>/dev/null || echo "warning: no LICENSE.txt for ffmpeg" >&2

# installer: makensis reads paths relative to the .nsi script
makensis -V2 -DVERSION="$V" -DVERSION_NUM="${V%%-*}" -DSOURCE="$PWD/$D" -DOUTPUT="$PWD/CheckMate_v${V}_Setup.exe" \
  packaging/installer/checkmate.nsi

ls -la "CheckMate_v${V}_Setup.exe"
