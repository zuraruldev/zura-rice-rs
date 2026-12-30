#!/usr/bin/env bash
set -euo pipefail
: "${ZURA_OUT:?}" "${ZURA_IPC:?}" "${ZURA_PID:?}"
[[ $ZURA_IPC == "$XDG_RUNTIME_DIR"/sway-ipc.* && $WAYLAND_DISPLAY == "$XDG_RUNTIME_DIR"/wayland-* && $DBUS_SESSION_BUS_ADDRESS == unix:path="$XDG_RUNTIME_DIR/bus" ]]
shot(){ grim "$ZURA_OUT/$1.png"; }
if [[ $1 == startup ]]; then python3 tests/check_startup.py | tee "$ZURA_OUT/startup-mib"; fi
# Wait for a rendered frame, not just a connected Wayland client.
for n in {1..30}; do
 kill -0 "$ZURA_PID"
 shot desktop
 max=$(magick "$ZURA_OUT/desktop.png" -crop 225x140+310+504 -format '%[fx:maxima>.5]' info:)
 [[ $max == 1 ]] && break
done
[[ $max == 1 ]]
grep -q 'renderer: iced_tiny_skia' "$ZURA_OUT/shell.log"
grep -E '^(Rss|Pss):' "/proc/$ZURA_PID/smaps_rollup"
if [[ $1 == smoke || $1 == startup ]]; then exit 0; fi
python3 tests/scenario.py "$1"
