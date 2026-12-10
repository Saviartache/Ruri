#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
archive=${1:?Expected output .tar.gz path}
release="${CARGO_TARGET_DIR:-target}/release"
platform=$(cargo pkgid --locked -p ruri-platform)
icons=$(cargo build --release --workspace --locked --message-format=json-render-diagnostics |
    jq -er --arg platform "$platform" \
        'select(.reason == "build-script-executed" and .package_id == $platform) | .out_dir')
stage=$(mktemp -d "${TMPDIR:-/tmp}/ruri.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT

case "$OSTYPE" in
    darwin*)
        contents="$stage/Ruri.app/Contents"
        mkdir -p "$contents/MacOS" "$contents/Resources"
        cp "$release/ruri" "$release/ruri-files" "$contents/MacOS/"
        iconutil -c icns "$icons/ruri.iconset" -o "$contents/Resources/ruri.icns"
        cp assets/macos/Info.plist "$contents/Info.plist"
        version=$("$contents/MacOS/ruri" --version)
        plutil -insert CFBundleVersion -string "${version#Ruri }" "$contents/Info.plist"
        plutil -insert CFBundleShortVersionString -string "${version#Ruri }" "$contents/Info.plist"
        plutil -lint "$contents/Info.plist"
        codesign --force --sign - "$contents/MacOS/ruri-files" "$stage/Ruri.app"
        codesign --verify --deep --strict "$stage/Ruri.app"
        zip -qjX "$stage/Ruri-icons.zip" assets/icon.svg assets/tray.svg \
            "$icons/icon.png" "$icons/icon.ico" "$contents/Resources/ruri.icns" \
            "$icons/tray.png" "$icons/tray-contrast.png"
        unzip -tq "$stage/Ruri-icons.zip"
        mkdir -p dist
        mv "$stage/Ruri-icons.zip" dist/
        ln -s Ruri.app/Contents/MacOS/ruri "$stage/ruri"
        ln -s Ruri.app/Contents/MacOS/ruri-files "$stage/ruri-files"
        resources=(Ruri.app)
        ;;
    linux*)
        cp "$release/ruri" "$release/ruri-files" assets/linux/ruri.desktop "$stage/"
        cp "$icons/icon.png" "$stage/ruri.png"
        cp assets/icon.svg "$stage/ruri.svg"
        resources=(ruri.desktop ruri.png ruri.svg)
        ;;
    *) printf 'Unsupported target: %s\n' "$OSTYPE" >&2; exit 1 ;;
esac

"$stage/ruri" --version
tar -czf "$archive" README.md docs -C "$PWD/plugins/files" manifest.json \
    -C "$stage" ruri ruri-files "${resources[@]}"
