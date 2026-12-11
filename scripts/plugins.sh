# Shared by the launchers and packagers, from the project root.
plugins=()
packages=()
workers=()
while IFS= read -r name || [[ -n "$name" ]]; do
    name=${name%$'\r'}
    [[ $name =~ ^[a-z][a-z0-9_]*$ ]] || { echo 'Invalid plugin name' >&2; exit 1; }
    plugins+=("$name")
    packages+=(-p "ruri-$name")
    workers+=("ruri-$name")
done < scripts/plugins.txt
[[ ${#plugins[@]} == 10 ]] || { echo 'Expected ten plugins' >&2; exit 1; }

stage_dlls() {
    local release=$1 destination=$2 name
    mkdir -p "$destination"
    for name in "${plugins[@]}"; do
        cp "$release/ruri_$name.dll" "$destination/ruri-$name.dll"
    done
}
