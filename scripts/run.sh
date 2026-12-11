#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
target_dir=${CARGO_TARGET_DIR:-"$PWD/target"}
source scripts/plugins.sh
release="$target_dir/release"
bundled="$release/bundled"
[[ ! -L "$bundled" ]] || { echo "Unexpected symlink: $bundled" >&2; exit 1; }
# Cargo outputs are already on this volume. Reuse an up-to-date worker even on
# Windows, where an active DLL may be locked by its worker process.
link_worker() {
    [[ ! -L "$2" ]] || { echo "Unexpected symlink: $2" >&2; return 1; }
    [[ "$1" -ef "$2" ]] || ln -f "$1" "$2" || cp "$1" "$2"
}
case "$OSTYPE" in
    msys*|cygwin*|mingw*)
        cargo build --release --locked --target-dir "$target_dir" \
            -p ruri-desktop "${packages[@]}" --bin ruri --lib
        layout=dll
        stage_dlls "$release" "$bundled" link_worker
        ;;
    *)
        cargo build --release --locked --target-dir "$target_dir" -p ruri-desktop "${packages[@]}" --bins
        layout=worker
        stage_workers "$release" "$bundled" link_worker
        ;;
esac
# Retire only artifacts this launcher staged in a previous build.
inventory="$release/.ruri-$layout-inventory"
if [[ -f "$inventory" ]]; then
    while IFS= read -r name; do
        [[ $name =~ $plugin_name_pattern && ! -f "plugins/$name/manifest.json" ]] || continue
        if [[ $layout == dll ]]; then
            rm -f -- "$bundled/ruri-$name.dll"
        elif [[ -d "$bundled/$name" && ! -L "$bundled/$name" ]]; then
            rm -f -- "$bundled/$name/manifest.json" "$bundled/$name/ruri-$name"
            if [[ -z $(ls -A "$bundled/$name") ]]; then rmdir "$bundled/$name"; fi
        fi
    done < "$inventory"
fi
next=$(mktemp "$inventory.XXXXXXXX")
trap 'rm -f -- "$next"' EXIT
printf '%s\n' "${plugins[@]}" > "$next"
mv -f -- "$next" "$inventory"
exec "$target_dir/release/ruri" "$@"
