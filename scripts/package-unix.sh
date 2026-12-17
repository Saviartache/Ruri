#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
archive=${1:?Expected output archive path}
case "$OSTYPE:$archive" in
    darwin*:*.zip|darwin*:*.tar.gz)
        [[ "$(uname -m)" == arm64 ]] || { echo 'macOS packaging requires Apple Silicon in ARM64 mode' >&2; exit 1; }
        ;;
    linux*:*.tar.gz) ;;
    *) printf 'Unsupported archive for %s: %s\n' "$OSTYPE" "$archive" >&2; exit 1 ;;
esac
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
        for binary in ruri "${workers[@]}"; do
            [[ "$(lipo -archs "$release/$binary")" == arm64 ]] || {
                printf 'Expected an ARM64 executable for %s\n' "$binary" >&2
                exit 1
            }
        done
        contents="$stage/Ruri.app/Contents"
        mkdir -p "$contents/MacOS" "$contents/Resources"
        cp "$release/ruri" "$contents/MacOS/"
        stage_workers "$release" "$contents/Resources/bundled"
        for name in "${plugins[@]}"; do
            worker="bundled/$name/ruri-$name"
            codesign --force --sign - "$contents/Resources/$worker"
            ln -s "Ruri.app/Contents/Resources/$worker" "$stage/ruri-$name"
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
        stage_workers "$release" "$stage/bundled"
        for name in "${plugins[@]}"; do
            ln -s "bundled/$name/ruri-$name" "$stage/ruri-$name"
        done
        cp "$icons/icon.png" "$stage/ruri.png"
        cp assets/icon.svg "$stage/ruri.svg"
        resources=(bundled ruri.desktop ruri.png ruri.svg)
        ;;
esac

if [[ "$archive" == *.zip ]]; then
    ditto -c -k --norsrc "$stage" "$archive"
else
    export COPYFILE_DISABLE=1
    tar -czf "$archive" README.md docs assets/icon.svg assets/screenshots -C "$stage" ruri "${workers[@]}" "${resources[@]}"
fi
