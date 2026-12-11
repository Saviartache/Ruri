# Shared by the launchers and packagers, from the project root.
plugins=()
packages=()
workers=()
plugin_name_pattern='^[a-z][a-z0-9_-]*$'
for manifest in plugins/*/manifest.json; do
    [[ -f "$manifest" ]] || { echo 'No bundled plugin manifests found' >&2; exit 1; }
    dir=${manifest%/*}
    name=${dir##*/}
    [[ $name =~ $plugin_name_pattern ]] || { echo "Invalid plugin directory: $dir" >&2; exit 1; }
    plugins+=("$name")
    packages+=(-p "ruri-$name")
    workers+=("ruri-$name")
done

stage_dlls() {
    local release=$1 destination=$2 copy=${3:-cp} name
    mkdir -p "$destination"
    for name in "${plugins[@]}"; do
        "$copy" "$release/ruri_${name//-/_}.dll" "$destination/ruri-$name.dll"
    done
}

stage_workers() {
    local release=$1 destination=$2 copy=${3:-cp} name
    for name in "${plugins[@]}"; do
        if [[ -L "$destination/$name" || -L "$destination/$name/manifest.json" ]]; then
            echo "Unexpected symlink in plugin package: $name" >&2
            return 1
        fi
        mkdir -p "$destination/$name"
        cp "plugins/$name/manifest.json" "$destination/$name/manifest.json"
        "$copy" "$release/ruri-$name" "$destination/$name/ruri-$name"
    done
}
