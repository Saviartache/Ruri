# Shared by the Windows ZIP builder and Git Bash launcher, from the project root.
plugins=()
packages=()
while IFS= read -r name || [[ -n "$name" ]]; do
    name=${name%$'\r'}
    [[ $name =~ ^[a-z][a-z0-9_]*$ ]] || { echo 'Invalid Windows plugin name' >&2; exit 1; }
    plugins+=("$name")
    packages+=(-p "ruri-$name")
done < scripts/windows-plugins.txt
[[ ${#plugins[@]} == 10 ]] || { echo 'Expected ten Windows plugins' >&2; exit 1; }

stage_plugins() {
    local release=$1 destination=$2 name
    mkdir -p "$destination"
    for name in "${plugins[@]}"; do
        cp "$release/ruri_$name.dll" "$destination/ruri-$name.dll"
    done
}
