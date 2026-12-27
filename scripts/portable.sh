#!/usr/bin/env bash
# Pack the portable copy for Windows: portable.sh <folder with the built programs> <file.zip>
set -euo pipefail
cd "$(dirname "$0")/.."
from="$1" to="$2"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/Pumice/cli" "$(dirname "$to")"
# First of all: Git Bash takes this name for Pumice-Portable.exe once that exists, and would write into the program.
echo "This file keeps everything of Pumice in the data folder beside it. Do not delete it." > "$work/Pumice/pumice-portable"
# "portable" in the name tells the program that it must not run alone, straight from the .zip file.
cp "$from/pumice-desktop.exe" "$work/Pumice/Pumice-Portable.exe"
cp "$from/pumice.exe" "$work/Pumice/cli/pumice.exe"
cmp "$from/pumice-desktop.exe" "$work/Pumice/Pumice-Portable.exe"
[ "$(find "$work/Pumice" -maxdepth 1 -type f -size -2 -iname pumice-portable | wc -l)" = 1 ] || { echo "the marker is missing" >&2; exit 1; }
cp LICENSE "$work/Pumice/LICENSE.txt"
cp docs/portable.txt "$work/Pumice/README.txt"
out="$(cd "$(dirname "$to")" && pwd)/$(basename "$to")"
rm -f "$out"
if command -v 7z > /dev/null; then
  (cd "$work" && 7z a -bso0 -mx=${LEVEL:-9} -tzip "$(cygpath -w "$out")" Pumice)
else
  python -c 'import shutil, sys; shutil.make_archive(sys.argv[1], "zip", sys.argv[2], "Pumice")' "$(cygpath -w "${out%.zip}")" "$(cygpath -w "$work")"
fi
