#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
target_dir=${CARGO_TARGET_DIR:-"$PWD/target"}
source scripts/plugins.sh
case "$OSTYPE" in
    msys*|cygwin*|mingw*)
        cargo build --release --locked --target-dir "$target_dir" \
            -p ruri-desktop "${packages[@]}" --bin ruri --lib
        stage_dlls "$target_dir/release" "$target_dir/release/plugins"
        ;;
    *)
        cargo build --release --locked --target-dir "$target_dir" -p ruri-desktop "${packages[@]}" --bins
        ;;
esac
exec "$target_dir/release/ruri" "$@"
