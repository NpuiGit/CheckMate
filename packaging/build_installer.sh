#!/usr/bin/env bash
# Assemble le dossier d'installation et compile l'installateur CheckMate_Setup_<build>.exe (NSIS).
#
#   packaging/build_installer.sh <identifiant de build>     ex. 0.4.11 ou 0.4.11-g1a2b3c4
#
# Prérequis : CheckMate.exe déjà compilé (cargo build --release --target x86_64-pc-windows-gnu),
# makensis (paquet « nsis »), curl et unzip. ffmpeg (BtbN GPL shared) est téléchargé une fois dans
# dist/ffmpeg_cache ; FFMPEG_URL permet d'en choisir un autre.
# Résultat : dist/CheckMate_Setup_<build>.exe
set -euo pipefail

BUILD_ID="${1:?identifiant de build attendu (ex. 0.4.11)}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION_NUM="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
EXE="${EXE:-target/x86_64-pc-windows-gnu/release/checkmate.exe}"
FFMPEG_URL="${FFMPEG_URL:-https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl-shared.zip}"

[ -f "$EXE" ] || { echo "introuvable : $EXE (compiler d'abord CheckMate)" >&2; exit 1; }

# ffmpeg (ffmpeg.exe, ffprobe.exe et DLL)
FF=dist/ffmpeg_cache
if [ ! -f "$FF/ffmpeg.exe" ]; then
  rm -rf "$FF" dist/ffmpeg_x && mkdir -p "$FF"
  curl -sSL -o dist/ffmpeg.zip "$FFMPEG_URL"
  unzip -q dist/ffmpeg.zip -d dist/ffmpeg_x
  F=$(find dist/ffmpeg_x -maxdepth 1 -mindepth 1 -type d | head -1)
  cp "$F"/bin/*.exe "$F"/bin/*.dll "$FF"/
  cp "$F"/LICENSE.txt "$FF"/ 2>/dev/null || true
  rm -rf dist/ffmpeg_x dist/ffmpeg.zip
fi

# dossier installé : CheckMate.exe, README.md, exemples\, ffmpeg\
D=dist/CheckMate
rm -rf "$D" && mkdir -p "$D/ffmpeg"
cp "$EXE" "$D/CheckMate.exe"
cp README.md "$D/"
cp -r packaging/exemples "$D/exemples"
cp "$FF"/* "$D/ffmpeg/"

OUT="$ROOT/dist/CheckMate_Setup_${BUILD_ID}.exe"
makensis -V2 -DBUILD_ID="$BUILD_ID" -DVERSION_NUM="$VERSION_NUM" -DSRC="$ROOT/$D" -DOUTFILE="$OUT" packaging/installer.nsi
ls -la "$OUT"
