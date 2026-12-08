#!/usr/bin/env bash
# Assemble les livrables Windows d'une version (utilisé par .github/workflows/release.yml, lançable en local).
#
#   packaging/assembler.sh X.Y.Z chemin/CheckMate.exe dossier_ffmpeg
#   (X.Y.Z-beta.N pour une préversion)
#
# dossier_ffmpeg : dossier qui contient ffmpeg.exe, ffprobe.exe, leurs DLL et LICENSE.txt
# (le dossier bin\ d'une build BtbN, avec LICENSE.txt copié à côté).
#
# Produit, à la racine du dépôt :
#   dist/CheckMate/                       contenu installé
#   CheckMate_vX.Y.Z_Setup.exe     installateur (NSIS : paquet « nsis » sous Debian / Ubuntu)
set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage : $0 X.Y.Z chemin/CheckMate.exe dossier_ffmpeg" >&2
  exit 2
fi
V=$1
EXE=$(realpath "$2")
FF=$(realpath "$3")
cd "$(dirname "$0")/.."

for f in "$FF/ffmpeg.exe" "$FF/ffprobe.exe"; do
  [ -f "$f" ] || { echo "manque $f" >&2; exit 1; }
done

D=dist/CheckMate
rm -rf dist
mkdir -p "$D/ffmpeg"
cp "$EXE" "$D/CheckMate.exe"
cp README.md CHANGELOG.md "$D/"
# licences d'OpenColorIO et de ses dépendances, liés en statique dans l'exe
cp packaging/licences-tierces.txt "$D/"
mkdir -p "$D/docs"
cp docs/utilisation.md "$D/docs/"
cp -r packaging/exemples "$D/exemples"
cp "$FF"/*.exe "$FF"/*.dll "$D/ffmpeg/" 2>/dev/null || cp "$FF"/*.exe "$D/ffmpeg/"
cp "$FF/LICENSE.txt" "$D/ffmpeg/" 2>/dev/null || echo "avertissement : pas de LICENSE.txt pour ffmpeg" >&2

# installateur : makensis lit les chemins par rapport au script .nsi
makensis -V2 -DVERSION="$V" -DVERSION_NUM="${V%%-*}" -DSOURCE="$PWD/$D" -DSORTIE="$PWD/CheckMate_v${V}_Setup.exe" \
  packaging/installateur/checkmate.nsi

ls -la "CheckMate_v${V}_Setup.exe"
