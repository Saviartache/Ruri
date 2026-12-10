#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
target_dir=${CARGO_TARGET_DIR:-"$PWD/target"}
cargo build --release --locked --target-dir "$target_dir" -p ruri-desktop -p ruri-files
case "$OSTYPE" in
    msys*|cygwin*|mingw*)
        mkdir -p "$target_dir/release/plugins"
        cp "$target_dir/release/ruri_files.dll" "$target_dir/release/plugins/ruri-files.dll"
        ;;
esac
exec "$target_dir/release/ruri" "$@"
