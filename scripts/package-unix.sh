#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
archive=${1:?Expected output .tar.gz path}
source scripts/plugins.sh
release="${CARGO_TARGET_DIR:-target}/release"
platform=$(cargo pkgid --locked -p ruri-platform)
icons=$(cargo build --release --locked -p ruri-desktop "${packages[@]}" --bins --message-format=json-render-diagnostics |
    jq -er --arg platform "$platform" \
        'select(.reason == "build-script-executed" and .package_id == $platform) | .out_dir')
stage=$(mktemp -d "${TMPDIR:-/tmp}/ruri.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT

case "$OSTYPE" in
    darwin*)
        contents="$stage/Ruri.app/Contents"
        mkdir -p "$contents/MacOS" "$contents/Resources"
        cp "$release/ruri" "$contents/MacOS/"
        for worker in "${workers[@]}"; do
            cp "$release/$worker" "$contents/MacOS/"
            codesign --force --sign - "$contents/MacOS/$worker"
            ln -s "Ruri.app/Contents/MacOS/$worker" "$stage/$worker"
        done
        iconutil -c icns "$icons/ruri.iconset" -o "$contents/Resources/ruri.icns"
        cp assets/macos/Info.plist "$contents/Info.plist"
        version=$("$contents/MacOS/ruri" --version)
        plutil -insert CFBundleVersion -string "${version#Ruri }" "$contents/Info.plist"
        plutil -insert CFBundleShortVersionString -string "${version#Ruri }" "$contents/Info.plist"
        plutil -lint "$contents/Info.plist"
        codesign --force --sign - "$stage/Ruri.app"
        codesign --verify --deep --strict "$stage/Ruri.app"
        ln -s Ruri.app/Contents/MacOS/ruri "$stage/ruri"
        resources=(Ruri.app)
        ;;
    linux*)
        cp "$release/ruri" assets/linux/ruri.desktop "$stage/"
        for worker in "${workers[@]}"; do
            cp "$release/$worker" "$stage/"
        done
        cp "$icons/icon.png" "$stage/ruri.png"
        cp assets/icon.svg "$stage/ruri.svg"
        resources=(ruri.desktop ruri.png ruri.svg)
        ;;
    *) printf 'Unsupported target: %s\n' "$OSTYPE" >&2; exit 1 ;;
esac

"$stage/ruri" --version
bash tests/unix/bundle.sh "$stage"
export COPYFILE_DISABLE=1
tar -czf "$archive" README.md docs -C "$stage" ruri "${workers[@]}" "${resources[@]}"
