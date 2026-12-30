"""Own a private compositor process group and clean up even on interruption."""
import json
import os
from pathlib import Path
import shlex
import signal
import subprocess
import sys
import tempfile
import time


SETTINGS_MODES = ('settings', 'settings-bench', 'mixed-soak', 'hyprland', 'hyprland-login')
SIDEBAR_MODES = ('sidebars', 'sidebars-bench', *SETTINGS_MODES)
OVERLAY_MODES = ('overlays', 'overlays-bench', *SIDEBAR_MODES)


def wait_owned_group(child):
    # Preserve ownership of the PGID until every signal has been sent.
    try:
        os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOWAIT)
    except BaseException:
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        try:
            os.killpg(child.pid, signal.SIGTERM)
            deadline = time.monotonic() + 3
            while time.monotonic() < deadline:
                if os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOWAIT | os.WNOHANG):
                    break
                time.sleep(.05)
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        finally:
            child.wait()
        raise
    return child.wait()


def private_env(root, runtime, mode='smoke'):
    for folder in ('config', 'cache', 'data', 'home'):
        (runtime / folder).mkdir(mode=0o700)
    env = {
        'HOME': str(runtime / 'home'), 'XDG_CONFIG_HOME': str(runtime / 'config'),
        'XDG_CACHE_HOME': str(runtime / 'cache'), 'XDG_DATA_HOME': str(runtime / 'data'),
        'XDG_RUNTIME_DIR': str(runtime), 'LANG': 'C.UTF-8',
        'PATH': f'{root}/target/headless/usr/bin:/usr/bin:/bin',
        'LD_LIBRARY_PATH': f'{root}/target/headless/usr/lib',
        'ZURA_HOST_DISPLAY': os.environ['WAYLAND_DISPLAY'],
        'ZURA_HOST_RUNTIME': os.environ['XDG_RUNTIME_DIR'],
        'ZURA_HOST_BUS': os.environ['DBUS_SESSION_BUS_ADDRESS'],
        'ZURA_BINARY': os.environ.get('ZURA_BINARY', str(root / 'target/release/zura-rice-rs')),
        'LLVM_PROFILE_FILE': os.environ.get('LLVM_PROFILE_FILE', str(root / 'target/%p.profraw')),
    }
    lines = []
    if wallpaper := os.environ.get('ZURA_WALLPAPER'):
        source = Path(wallpaper)
        if not source.is_absolute() or not source.is_file():
            raise ValueError('ZURA_WALLPAPER must be an absolute path to a local file')
        link = runtime / 'home' / ('background' + source.suffix)
        link.symlink_to(source)
        lines.append('wallpaper = ' + json.dumps(str(link), ensure_ascii=False))
    if mode in OVERLAY_MODES:
        probe = str(root / 'tests/capture_probe.py')
        lines.append('snip_command = ' + json.dumps(['/usr/bin/python3', probe, 'snip']))
        lines.append('color_picker_command = ' + json.dumps(['/usr/bin/python3', probe, 'picker']))
    if mode in SIDEBAR_MODES:
        stub_bin = _install_sidebar_stubs(runtime)
        env['PATH'] = f"{stub_bin}:{env['PATH']}"
        lines.append('inhibit_command = ' + json.dumps(['/usr/bin/sleep', '300']))
        if mode == 'hyprland-login':
            lines.append('lock_command = ' + json.dumps([str(stub_bin / 'loginctl'), 'lock-session']))
            lines.append('logout_command = ' + json.dumps([str(stub_bin / 'hyprctl'), 'dispatch', 'exit']))
            lines.append('suspend_command = ' + json.dumps([str(stub_bin / 'systemctl'), 'suspend']))
            lines.append('reboot_command = ' + json.dumps([str(stub_bin / 'systemctl'), 'reboot']))
            lines.append('shutdown_command = ' + json.dumps([str(stub_bin / 'systemctl'), 'poweroff']))
    if mode in SETTINGS_MODES:
        _install_settings_fixtures(runtime, env)
    if lines:
        config_dir = runtime / 'config/zura-rice-rs'
        config_dir.mkdir(mode=0o700)
        cfg = config_dir / 'config.toml'
        cfg.write_text('\n'.join(lines) + '\n', encoding='utf-8')
        cfg.chmod(0o600)
    return env


def _install_settings_fixtures(runtime, env):
    pictures = runtime / 'home/Pictures'
    pictures.mkdir(mode=0o700)
    walls = pictures / 'Wallpapers'
    walls.mkdir(mode=0o700)
    blue = subprocess.check_output([
        'magick', '-size', '384x216', 'xc:#184574', 'PNG24:-',
    ], env=env)
    for name, data in (('Blue.png', blue), ('Slate.png', b'not a PNG')):
        image = walls / name
        image.write_bytes(data)
        image.chmod(0o600)

    helper = runtime / 'bin/zura-test-settings'
    helper.write_text("""#!/bin/sh
set -eu
unset SWAYSOCK I3SOCK DISPLAY WAYLAND_SOCKET HYPRLAND_INSTANCE_SIGNATURE
case "$WAYLAND_DISPLAY" in
    wayland-[0-9]) export WAYLAND_DISPLAY="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ;;
    *) exit 1 ;;
esac
exec "$ZURA_BINARY" ctl settings
""", encoding='utf-8')
    helper.chmod(0o700)


def _install_sidebar_stubs(runtime):
    """Install private hardware stubs in runtime/bin so host devices are never touched."""
    stub_bin = runtime / 'bin'
    state_dir = runtime / 'stubs'
    stub_bin.mkdir(mode=0o700, exist_ok=True)
    state_dir.mkdir(mode=0o700, exist_ok=True)
    for name, value in (
        ('wifi', 'enabled\n'),
        ('bt', 'yes\n'),
        ('mic', 'unmuted\n'),
        ('sink_vol', '0.57\n'),
        ('sink_muted', 'no\n'),
        ('bri', '35\n'),
        ('night_light', 'off\n'),
        ('game_mode', 'off\n'),
    ):
        state_file = state_dir / name
        state_file.write_text(value, encoding='utf-8')
        state_file.chmod(0o600)

    q_state = shlex.quote(str(state_dir))
    scripts = {
        'nmcli': f"""#!/bin/sh
S={q_state}
case "$*" in
  *"WIFI g"*) cat "$S/wifi" ;;
  *"TYPE,STATE,CONNECTION dev"*)
    if [ "$(cat "$S/wifi")" = "enabled" ]; then
      echo "wifi:connected:IsolatedTestWiFi"
    else
      echo "wifi:unavailable:"
    fi
    ;;
  "radio wifi off") echo "disabled" > "$S/wifi" ;;
  "radio wifi on") echo "enabled" > "$S/wifi" ;;
esac
""",
        'bluetoothctl': f"""#!/bin/sh
S={q_state}
case "$*" in
  "show")
    echo "Controller AA:BB:CC:DD:EE:FF (public)"
    echo "	Powered: $(cat "$S/bt")"
    ;;
  "devices Connected")
    if [ "$(cat "$S/bt")" = "yes" ]; then
      echo "Device 11:22:33:44:55:66 Studio Buds"
    fi
    ;;
  "power off") echo "no" > "$S/bt" ;;
  "power on") echo "yes" > "$S/bt" ;;
esac
""",
        'wpctl': f"""#!/bin/sh
S={q_state}
case "$1 $2" in
  "get-volume @DEFAULT_AUDIO_SINK@")
    v=$(cat "$S/sink_vol")
    if [ "$(cat "$S/sink_muted")" = "yes" ]; then echo "Volume: $v [MUTED]"; else echo "Volume: $v"; fi
    ;;
  "get-volume @DEFAULT_AUDIO_SOURCE@")
    if [ "$(cat "$S/mic")" = "muted" ]; then echo "Volume: 0.80 [MUTED]"; else echo "Volume: 0.80"; fi
    ;;
  "set-mute @DEFAULT_AUDIO_SOURCE@")
    if [ "$(cat "$S/mic")" = "muted" ]; then echo "unmuted" > "$S/mic"; else echo "muted" > "$S/mic"; fi
    ;;
  "set-mute @DEFAULT_AUDIO_SINK@")
    if [ "$(cat "$S/sink_muted")" = "yes" ]; then echo "no" > "$S/sink_muted"; else echo "yes" > "$S/sink_muted"; fi
    ;;
  "set-volume @DEFAULT_AUDIO_SINK@")
    pct=$(echo "$3" | tr -dc '0-9')
    python3 -c "import sys; print(f'{{int(sys.argv[1])/100:.2f}}')" "${{pct:-50}}" > "$S/sink_vol"
    ;;
esac
""",
        'brightnessctl': f"""#!/bin/sh
S={q_state}
if [ "$2" = "set" ] && [ -n "$3" ]; then
  pct=$(echo "$3" | tr -dc '0-9')
  echo "${{pct:-35}}" > "$S/bri"
fi
b=$(cat "$S/bri")
echo "stub_backlight,backlight,$b,$b%,100"
""",
        'hyprsunset': f"""#!/bin/sh
S={q_state}
echo "on" > "$S/night_light"
""",
        'hyprctl': f"""#!/bin/sh
S={q_state}
case "$*" in
  "dispatch exit")
    echo "hyprctl $*" >> "$S/power.log"
    [ -f "$S/power_fail" ] && exit 1
    exit 0
    ;;
  *"getoption animations:enabled"*)
    if [ "$(cat "$S/game_mode")" = "on" ]; then echo "int: 0"; else echo "int: 1"; fi
    ;;
  *"animations:enabled 0"*) echo "on" > "$S/game_mode" ;;
  *"reload"*) echo "off" > "$S/game_mode" ;;
esac
""",
        'loginctl': f"""#!/bin/sh
S={q_state}
echo "loginctl $*" >> "$S/power.log"
[ -f "$S/power_fail" ] && exit 1
exit 0
""",
        'systemctl': f"""#!/bin/sh
S={q_state}
echo "systemctl $*" >> "$S/power.log"
[ -f "$S/power_fail" ] && exit 1
exit 0
""",
        'pgrep': f"""#!/bin/sh
S={q_state}
for a in "$@"; do
  if [ "$a" = "hyprsunset" ]; then
    [ "$(cat "$S/night_light")" = "on" ] && exit 0 || exit 1
  fi
done
exit 1
""",
        'pkill': f"""#!/bin/sh
S={q_state}
for a in "$@"; do
  if [ "$a" = "hyprsunset" ]; then
    echo "off" > "$S/night_light"
    exit 0
  fi
done
exit 1
""",
        'systemd-inhibit': """#!/bin/sh
exit 1
""",
        'slurp': """#!/bin/sh
exit 1
""",
        'hyprpicker': """#!/bin/sh
exit 1
""",
    }
    for name, body in scripts.items():
        path = stub_bin / name
        path.write_text(body, encoding='utf-8')
        path.chmod(0o700)
    return stub_bin


def interrupted(_signum, _frame):
    raise KeyboardInterrupt


def run(mode):
    if mode not in ('probe', 'startup', 'smoke', 'tray', 'edge', 'bench', 'reconnect', *OVERLAY_MODES):
        raise ValueError('unknown test scenario')
    root = Path(__file__).resolve().parents[1]
    (root / 'target').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='zura-test.', dir=os.environ['XDG_RUNTIME_DIR']) as tmp:
        env = private_env(root, Path(tmp), mode)
        signal.signal(signal.SIGTERM, interrupted)
        if mode == 'hyprland':
            cmd = ['/usr/bin/python3', 'tests/hyprland_trial.py']
        elif mode == 'hyprland-login':
            cmd = ['/usr/bin/python3', 'tests/hyprland_trial.py', '--login']
        else:
            cmd = ['/usr/bin/bash', 'tests/nested.sh', '--private', mode]
        process = subprocess.Popen(cmd, cwd=root, env=env, start_new_session=True)
        return wait_owned_group(process)


if __name__ == '__main__':
    sys.exit(run(sys.argv[1]))
