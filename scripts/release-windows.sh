#!/usr/bin/env bash
# The files for Windows x64, built and signed on the computer of the maintainer. GitHub builds the other systems.
#
#   scripts/release-windows.sh          build and sign, into target/release-files
#   scripts/release-windows.sh upload   put them into the release of this version; do it right after pushing its tag
#
# The keys are in ~/.pumice-keys, or where PUMICE_KEYS says: updater.key and updater.password.txt.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-msvc
version="$(node -p "require('./apps/desktop/package.json').version")"
keys="${PUMICE_KEYS:-$HOME/.pumice-keys}"
out="$PWD/target/release-files/$version"

if [ "${1:-}" = upload ]; then
  gh release upload "v$version" "$out"/* --clobber
  exit
fi

[ -z "$(git status --porcelain --untracked-files=no)" ] || [ -n "${DIRTY:-}" ] || { echo "commit first: the files must match the tag" >&2; exit 1; }
rm -rf "$out"
mkdir -p "$out" apps/desktop/src-tauri/binaries

# Messages of a crash carry the paths of the source. They must not name whoever built it.
sep=$'\x1f'
flags=""
for pair in "$HOME=home" "${CARGO_HOME:-$HOME/.cargo}=cargo" "$PWD=pumice"; do
  flags="$flags${flags:+$sep}--remap-path-prefix=$(cygpath -w "${pair%=*}")=${pair##*=}"
done
export CARGO_ENCODED_RUSTFLAGS="$flags" CARGO_INCREMENTAL=0
# The same for the parts written in C. The - instead of a / keeps Git Bash from taking it for a path.
export CFLAGS="-d1trimfile:$(cygpath -w "$HOME")\\" CXXFLAGS="-d1trimfile:$(cygpath -w "$HOME")\\"
# The full optimisation of all crates at once needs more memory than a computer in use has left.
export CARGO_PROFILE_RELEASE_LTO="${LTO:-thin}"

cargo build --locked --release -p pumice-cli --target "$target"
cp "target/$target/release/pumice.exe" "apps/desktop/src-tauri/binaries/pumice-$target.exe"

export TAURI_SIGNING_PRIVATE_KEY="$(cat "$keys/updater.key")"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(tr -d '\r\n' < "$keys/updater.password.txt")"
# One thread: the last step of the app takes several GB for each of them.
(cd apps/desktop && CARGO_BUILD_JOBS="${JOBS:-1}" npx tauri build --target "$target" --bundles nsis,msi \
  --config '{"bundle":{"externalBin":["binaries/pumice"],"createUpdaterArtifacts":true}}')

for program in pumice pumice-desktop; do
  if grep -aqi "$(basename "$HOME")" "target/$target/release/$program.exe"; then
    echo "$program.exe contains the name of the user" >&2
    exit 1
  fi
done

find "target/$target/release/bundle" -type f \( -name "Pumice_${version}_*.exe*" -o -name "Pumice_${version}_*.msi*" \) -exec cp {} "$out/" \;
bash scripts/portable.sh "target/$target/release" "$out/Pumice_${version}_x64_portable.zip"
(cd apps/desktop && npx tauri signer sign --app-version "$version" "$out/Pumice_${version}_x64_portable.zip" > /dev/null)
python -c 'import sys, zipfile
z = zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED, compresslevel=9)
z.write(sys.argv[2], "pumice.exe"); z.write("LICENSE", "LICENSE"); z.close()' \
  "$(cygpath -w "$out/pumice-cli-$version-$target.zip")" "target/$target/release/pumice.exe"
ls -l "$out"
[ "$(ls "$out" | wc -l)" = 7 ] || { echo "7 files were expected" >&2; exit 1; }
