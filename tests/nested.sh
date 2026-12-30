#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
if [[ ${1:-} != --private ]]; then
    exec python3 tests/launch.py "${1:-smoke}"
fi
[[ $XDG_RUNTIME_DIR == "$ZURA_HOST_RUNTIME"/zura-test.* && $HOME == "$XDG_RUNTIME_DIR/home" && -z ${WAYLAND_DISPLAY:-} && -z ${DBUS_SESSION_BUS_ADDRESS:-} ]]
export WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus
out=$(mktemp -d "$root/target/run.XXXXXXXX")
echo "Test output: $out"
cleanup(){
 if [[ -n ${shell:-} ]]; then kill "$shell" 2>/dev/null || true; wait "$shell" || true; fi
 for pid in ${wm:-} ${bus:-}; do kill "$pid" 2>/dev/null || true; done
 wait || true
}
trap cleanup EXIT
trap 'exit 130' INT TERM
printf 'swaybg_command -
output * mode 1920x1080\nxwayland disable\ndefault_border none\n' > "$HOME/sway.conf"
if [[ $2 == settings || $2 == settings-bench || $2 == mixed-soak ]]; then
    printf '%s\n' 'bindsym Mod4+Escape exec "$XDG_RUNTIME_DIR/bin/zura-test-settings"' >> "$HOME/sway.conf"
fi
dbus-daemon --session --address="$DBUS_SESSION_BUS_ADDRESS" --nofork >"$out/bus.log" 2>&1 & bus=$!
sway -c "$HOME/sway.conf" >"$out/sway.log" 2>&1 & wm=$!
# Wait for the private compositor's sockets, never discover the host compositor.
python3 - <<'READY'
import os, time
from pathlib import Path
runtime = Path(os.environ['XDG_RUNTIME_DIR'])
for _ in range(150):
    if ((runtime / 'bus').is_socket() and any(p.is_socket() for p in runtime.glob('sway-ipc.*.sock'))
            and any(p.is_socket() for p in runtime.glob('wayland-?'))):
        break
    time.sleep(.04)
else:
    raise RuntimeError('Missing private sockets; see sway.log and bus.log')
READY
sockets=("$XDG_RUNTIME_DIR"/sway-ipc.*.sock); displays=("$XDG_RUNTIME_DIR"/wayland-?)
export WAYLAND_DISPLAY=${displays[0]}
ipc=${sockets[0]}
[[ -S $ipc && -S $WAYLAND_DISPLAY && -S $XDG_RUNTIME_DIR/bus ]]
ctl(){ swaymsg -s "$ipc" "$@"; }
ctl -t get_outputs -r | jq -e '.[0].rect|.width==1920 and .height==1080'
if [[ $2 == probe ]]; then exit; fi
if [[ $2 == tray || $2 == edge ]]; then export WAYLAND_DEBUG=client; fi
"$ZURA_BINARY" >"$out/shell.log" 2>&1 & shell=$!
unset WAYLAND_DEBUG
export ZURA_OUT=$out ZURA_IPC=$ipc ZURA_PID=$shell
bash tests/exercise.sh "$2" || { grep -E "renderer:|tray |set_size|^thread|keyboard.*enter|xdg_popup.*grab" "$out/shell.log" | tail -12; exit 1; }
