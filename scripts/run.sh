#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
target_dir=${CARGO_TARGET_DIR:-"$PWD/target"}
case "$OSTYPE" in
    msys*|cygwin*|mingw*)
        source scripts/windows-plugins.sh
        cargo build --release --locked --target-dir "$target_dir" \
            -p ruri-desktop "${packages[@]}" --bin ruri --lib
        stage_plugins "$target_dir/release" "$target_dir/release/plugins"
        ;;
    *)
        cargo build --release --locked --target-dir "$target_dir" -p ruri-desktop -p ruri-files
        ;;
esac
exec "$target_dir/release/ruri" "$@"
