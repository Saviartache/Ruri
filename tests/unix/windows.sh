#!/usr/bin/env bash
# Debian dependencies: xvfb xauth openbox x11-utils jq. Run with the plugin bin directory.
set -euo pipefail
bin=${1:?Usage: bash tests/unix/windows.sh /path/to/bin}
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK XAUTHORITY
exec xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' bash -euo pipefail -s -- "$bin" <<'X11'

bin=$1
umask 077
profile=$(mktemp -d /tmp/ruri-windows.XXXXXXXX)
trap 'for pid in ${worker:-} ${wm:-}; do kill "$pid" 2>/dev/null || true; done; rm -rf -- "$profile"' EXIT
export HOME="$profile" XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data"
export XDG_CACHE_HOME="$profile/cache" XDG_RUNTIME_DIR="$profile/runtime"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_RUNTIME_DIR"
export LC_ALL=C XDG_SESSION_TYPE=x11
openbox --sm-disable &
wm=$!
for ((i = 0; i < 100; i++)); do
    if xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id'; then break; fi
    sleep 0.05
done
xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id'
xmessage -title RuriTestWindow -geometry 320x180+100+120 'Window management test' &
for ((i = 0; i < 100; i++)); do
    if xprop -root _NET_CLIENT_LIST_STACKING | grep -q '0x'; then break; fi
    sleep 0.05
done
id=$(xwininfo -int -name RuriTestWindow | awk '/Window id:/ {print $4}')
[[ "$id" =~ ^[1-9][0-9]*$ ]]

geometry() {
    xwininfo -id "$id" | awk '
        /Absolute upper-left X:/ {x=$4}
        /Absolute upper-left Y:/ {y=$4}
        /Width:/ {w=$2}
        /Height:/ {h=$2}
        END {print x, y, w, h}'
}

expect_geometry() {
    local actual
    for ((i = 0; i < 100; i++)); do
        actual=$(geometry)
        if [[ "$actual" == "$1" ]]; then return; fi
        sleep 0.03
    done
    echo "Expected geometry '$1', got '$actual'" >&2
    return 1
}

request=0
rpc() {
    local method=$1 params=$2
    printf '{"jsonrpc":"2.0","id":%d,"method":"%s","params":%s}\n' \
        "$request" "$method" "$params" >&3
    IFS= read -r -t 5 reply <&4
    if ! jq -e --argjson id "$request" '.id == $id and has("result")' <<<"$reply" >/dev/null; then
        echo "$reply" >&2
        return 1
    fi
    request=$((request + 1))
}

invoke() {
    rpc command/execute "{\"action_id\":\"$1\",\"session_id\":1,\"target_window\":$id}"
}

original=$(geometry)
mkfifo "$profile/in" "$profile/out"
exec 3<>"$profile/in" 4<>"$profile/out"
"$bin/ruri-windows" <&3 >&4 3>&- 4>&- &
worker=$!
rpc initialize '{"protocol_version":1,"settings":{"edge":"32","gap":"0","cycle":"true"}}'
invoke left_half
expect_geometry "32 32 608 736"
invoke left_half
expect_geometry "32 32 810 736"
invoke right_half
expect_geometry "640 32 608 736"
invoke layout
jq -e '.result.push_view | tostring | ascii_downcase | contains("xmessage")' <<<"$reply" >/dev/null
invoke restore
expect_geometry "$original"
invoke minimize
for ((i = 0; i < 100; i++)); do
    if xprop -id "$id" WM_STATE | grep -q Iconic; then break; fi
    sleep 0.03
done
xprop -id "$id" WM_STATE | grep -q Iconic
rpc shutdown null
wait "$worker"
worker=
echo "X11 window placement, cycling, snapshot, restore and minimize passed"
X11
