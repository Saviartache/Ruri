#!/usr/bin/env bash
# Debian dependencies: xvfb xauth xclip jq. Always run on a new X server.
set -euo pipefail
bin=${1:?Usage: bash tests/unix/clipboard.sh /path/to/bin}
unset DISPLAY WAYLAND_DISPLAY XAUTHORITY
exec xvfb-run -a -s '-screen 0 640x480x24 -nolisten tcp' bash -euo pipefail -s -- "$bin" <<'X11'

rpc() {
    local method=$1 params=$2 reply
    printf '{"jsonrpc":"2.0","id":%d,"method":"%s","params":%s}\n' \
        "$request" "$method" "$params" >&3
    titles='[]'
    IFS= read -r -t 5 reply <&4
    if jq -e '.method == "search/results"' <<<"$reply" >/dev/null; then
        titles=$(jq -ce --argjson id "$request" \
            '.params | select(.request_id == $id) | [.results[].title]' <<<"$reply")
        IFS= read -r -t 5 reply <&4
    fi
    if ! jq -e --argjson id "$request" '.id == $id and has("result")' <<<"$reply" >/dev/null; then
        echo "Clipboard RPC failed for $method" >&2
        return 1
    fi
    request=$((request + 1))
}

start() {
    "$bin/ruri-clipboard" <&3 >&4 3>&- 4>&- &
    pid=$!
    request=0
    rpc initialize '{"protocol_version":1,"settings":{"record":"true","exclude":"ruri-excluded"}}'
}

stop() {
    rpc shutdown null
    wait "$pid"
    pid=
}

search() {
    rpc search '{"session_id":1,"query_id":1,"query":"","context":"history","limit":10,"timeout_ms":2000}'
}

copy() {
    local i
    # Keep the original X client alive so XRes can resolve the process owner.
    printf '%s' "$2" | "$1" -selection clipboard -in -quiet >/dev/null 2>&1 &
    for ((i = 0; i < 30; i++)); do
        if [[ $(timeout 1 xclip -selection clipboard -out 2>/dev/null) == "$2" ]]; then return; fi
        sleep 0.03
    done
    echo "xclip did not take ownership of the selection" >&2
    return 1
}

record() {
    local i
    # Initialization starts the listener asynchronously. Retry until subscribed.
    for ((i = 0; i < 40; i++)); do
        copy xclip "$1"
        sleep 0.05
        search
        if jq -e --arg value "$1" '.[0] == $value' <<<"$titles" >/dev/null; then return; fi
    done
    echo "Clipboard listener did not capture the X11 selection" >&2
    return 1
}

smoke() {
    bin=$1
    umask 077
    profile=$(mktemp -d /tmp/ruri-clipboard.XXXXXXXX)
    trap 'if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; fi; rm -rf -- "$profile"' EXIT
    export HOME="$profile" XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data"
    export XDG_CACHE_HOME="$profile/cache" XDG_RUNTIME_DIR="$profile/runtime" XDG_SESSION_TYPE=x11
    mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_RUNTIME_DIR"
    mkfifo "$profile/in" "$profile/out"
    exec 3<>"$profile/in" 4<>"$profile/out"
    # XRes resolves /proc/<pid>/exe, so a symlink or argv[0] cannot test this filter.
    cp "$(command -v xclip)" "$profile/ruri-excluded"

    start
    record first
    copy "$profile/ruri-excluded" private
    sleep 0.2
    record second
    [[ $titles == '["second","first"]' ]]
    stop

    start
    search
    [[ $titles == '["second","first"]' ]]
    stop
    echo "X11 clipboard capture, source exclusion and restart persistence passed"
}

smoke "$1"
X11
