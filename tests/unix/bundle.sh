#!/usr/bin/env bash
set -euo pipefail

bundle=${1:?Expected directory containing Ruri and its workers}
source scripts/plugins.sh
installed="$bundle/bundled"
if [[ -d "$bundle/Ruri.app" ]]; then installed="$bundle/Ruri.app/Contents/Resources/bundled"; fi
profile=$(mktemp -d "${TMPDIR:-/tmp}/ruri-profile.XXXXXXXX")
trap 'if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; fi; rm -rf -- "$profile"' EXIT
export HOME="$profile" XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data"
export XDG_CACHE_HOME="$profile/cache"
if [[ "$OSTYPE" == linux* ]]; then
    unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET SWAYSOCK DBUS_SESSION_BUS_ADDRESS
fi
mkdir -p "$HOME/Documents" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
mkfifo "$profile/input" "$profile/output"
exec 3<>"$profile/input" 4<>"$profile/output"

rpc() {
    local response
    printf '%s\n' "$1" >&3
    if ! IFS= read -r -t 10 response <&4 || ! jq -e "$2" <<<"$response" >/dev/null; then
        echo "Unexpected reply or timeout from $name" >&2
        return 1
    fi
}

# Verify operations that never send keystrokes, open applications or change system settings.
exercise() {
    case "$name" in
        calculator)
            rpc '{"jsonrpc":"2.0","id":1,"method":"action/execute","params":{"session_id":1,"action_id":"copy","result_id":"6*7"}}' \
                '.id == 1 and .result.host_operation.copy == "42"' ;;
        emoji)
            rpc '{"jsonrpc":"2.0","id":1,"method":"action/execute","params":{"session_id":1,"action_id":"paste","result_id":"😀"}}' \
                '.id == 1 and .result.host_operation.paste == "😀"' ;;
        snippets|windows)
            rpc '{"jsonrpc":"2.0","id":1,"method":"command/execute","params":{"session_id":1,"action_id":"create"}}' \
                '.id == 1 and (.result.push_view.fields | length) > 0' ;;
        typing)
            rpc '{"jsonrpc":"2.0","id":1,"method":"command/execute","params":{"session_id":1,"action_id":"start"}}' \
                '.id == 1 and (.result.practice | length) > 0' ;;
        applications)
            rpc '{"jsonrpc":"2.0","id":1,"method":"command/execute","params":{"session_id":1,"action_id":"refresh"}}' \
                '.id == 1 and (.result.notification | length) > 0' ;;
    esac
}

for name in "${plugins[@]}"; do
    worker="$bundle/ruri-$name"
    manifest="$installed/$name/manifest.json"
    cmp "plugins/$name/manifest.json" "$manifest"
    [[ -x "$worker" && "$worker" -ef "$installed/$name/ruri-$name" ]] || { echo "Missing executable: $name" >&2; exit 1; }
    request=$(jq -ce '
        [.settings[]? | { key: .id, value: (.default // "") }] | from_entries |
        with_entries(if (.key | test("^(applications|desktop|documents|downloads|media|start_menu|auto_quit|record|wayland|prompt)$"))
                     then .value = "false" else . end) |
        {jsonrpc: "2.0", id: 0, method: "initialize", params: {protocol_version: 1, settings: .}}
    ' "$manifest")
    "$worker" <&3 >&4 3>&- 4>&- &
    pid=$!
    rpc "$request" '.id == 0 and .result.ready.protocol_version == 1'
    exercise
    rpc '{"jsonrpc":"2.0","id":2,"method":"shutdown"}' '.id == 2 and .result == "none"'
    wait "$pid"
    pid=
    echo "Verified $name"
done
