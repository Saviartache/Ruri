#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
target=x86_64-pc-windows-gnu
target_dir=${CARGO_TARGET_DIR:-"$PWD/target"}
release="$target_dir/$target/release"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}

for tool in cargo "$CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER" upx zip unzip; do
    command -v "$tool" >/dev/null || { printf 'Missing tool: %s\n' "$tool" >&2; exit 1; }
done

source scripts/plugins.sh
bash vendor/rust-ui-kit/scripts/check-consumer.sh
cargo build --release --target "$target" --locked --target-dir "$target_dir" \
    -p ruri-desktop "${packages[@]}" --bin ruri --lib

package=$(cargo pkgid --locked -p ruri-desktop)
version=${package##*[#@]}
archive="Ruri-$version-Windows-x64.zip"
mkdir -p dist
stage=$(mktemp -d "$PWD/dist/.ruri.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT

# Compress only the executable so each DLL's manifest stays readable before launch.
upx --best --lzma -o "$stage/ruri.exe" "$release/ruri.exe"
upx -t "$stage/ruri.exe"
stage_dlls "$release" "$stage/bundled"

(cd "$stage" && zip -qX "$archive" ruri.exe bundled/*.dll)
unzip -tq "$stage/$archive"
[[ $(unzip -Z1 "$stage/$archive" | wc -l) -eq $((${#plugins[@]} + 1)) ]] || { echo 'Incomplete Windows ZIP' >&2; exit 1; }
mv -f -- "$stage/$archive" "dist/$archive"
printf 'Created %s/dist/%s\n' "$PWD" "$archive"
