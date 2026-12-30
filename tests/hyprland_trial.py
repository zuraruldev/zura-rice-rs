"""Isolated trial of zura-rice-rs on a private nested Hyprland 0.57.2 instance.

Uses virtual kwin_wayland solely as an isolated headless parent so Aquamarine
0.16 receives xdg_wm_base v6 + dmabuf without touching the host display, TTY,
logind session, live Hyprland socket, system bus, or host hardware.
"""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import shlex
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import time

import dbus


def _terminate_handler(_signum, _frame):
    raise SystemExit(130)


def stop_group(proc):
    if proc is None:
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            break
        time.sleep(.05)
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    try:
        proc.wait(timeout=2)
    except subprocess.TimeoutExpired:
        pass


def until(predicate, label, limit=15):
    deadline = time.monotonic() + limit
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.05)
    raise AssertionError(f'Timed out waiting for: {label}')


def verify_private_env():
    rt = Path(os.environ['XDG_RUNTIME_DIR']).resolve()
    host_rt = Path(os.environ['ZURA_HOST_RUNTIME']).resolve()
    rt_stat = rt.lstat()
    if (rt.parent != host_rt or not rt.name.startswith('zura-test.')
            or not stat.S_ISDIR(rt_stat.st_mode)
            or rt_stat.st_uid != os.getuid()
            or stat.S_IMODE(rt_stat.st_mode) & 0o077 != 0
            or any(ch in str(rt) for ch in ('\n', '\r'))
            or Path(os.environ['HOME']).resolve() != (rt / 'home').resolve()
            or any(k in os.environ for k in (
                'WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DBUS_SESSION_BUS_ADDRESS',
                'HYPRLAND_INSTANCE_SIGNATURE', 'SWAYSOCK', 'I3SOCK', 'DISPLAY',
            ))):
        raise RuntimeError('hyprland_trial requires private launch.py environment')
    return rt


def lua_escape(raw):
    return '"' + ''.join(
        f'\\{ord(ch):03d}' if ord(ch) < 32 or ord(ch) >= 127 else (
            '\\\\' if ch == '\\' else ('\\"' if ch == '"' else ch)
        )
        for ch in raw
    ) + '"'


def write_private_dbus_config(path, bus_addr):
    path.write_text(
        '<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"\n'
        ' "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">\n'
        '<busconfig>\n'
        '  <type>session</type>\n'
        f'  <listen>{bus_addr}</listen>\n'
        '  <policy context="default">\n'
        '    <allow send_destination="*" eavesdrop="true"/>\n'
        '    <allow eavesdrop="true"/>\n'
        '    <allow own="*"/>\n'
        '  </policy>\n'
        '</busconfig>\n',
        encoding='utf-8',
    )
    path.chmod(0o600)


def main():
    signal.signal(signal.SIGTERM, _terminate_handler)
    signal.signal(signal.SIGINT, _terminate_handler)

    rt = verify_private_env()
    root = Path(__file__).resolve().parents[1]
    out = Path(tempfile.mkdtemp(prefix='run.', dir=root / 'target'))
    print(f'Test output: {out}', flush=True)

    bus_addr = f'unix:path={rt}/bus'
    sys_bus_addr = f'unix:path={rt}/sysbus'
    base_env = dict(os.environ) | {
        'DBUS_SESSION_BUS_ADDRESS': bus_addr,
        'DBUS_SYSTEM_BUS_ADDRESS': sys_bus_addr,
    }
    sys_env = base_env | {'PATH': '/usr/bin:/bin'}
    sys_env.pop('LD_LIBRARY_PATH', None)

    bus = sysbus = kwin = hypr = shell = mpris = idle = lock = bus_conn = None
    with tempfile.TemporaryDirectory(prefix='zh', dir='/tmp') as htmp, ExitStack() as stack:
        hrt = Path(htmp)
        hrt.chmod(0o700)

        def open_log(name):
            return stack.enter_context((out / name).open('w', encoding='utf-8'))

        try:
            # 1. Private D-Bus session and empty private system bus (no host service activation)
            dbus_cfg = rt / 'home/dbus-session.conf'
            write_private_dbus_config(dbus_cfg, bus_addr)
            bus = subprocess.Popen(
                ['/usr/bin/dbus-daemon', f'--config-file={dbus_cfg}', '--nofork'],
                env=sys_env, stdout=open_log('bus.log'), stderr=subprocess.STDOUT,
                start_new_session=True,
            )
            sys_dbus_cfg = rt / 'home/dbus-system.conf'
            write_private_dbus_config(sys_dbus_cfg, sys_bus_addr)
            sysbus = subprocess.Popen(
                ['/usr/bin/dbus-daemon', f'--config-file={sys_dbus_cfg}', '--nofork'],
                env=sys_env, stdout=open_log('sysbus.log'), stderr=subprocess.STDOUT,
                start_new_session=True,
            )
            until(lambda: (rt / 'bus').is_socket() and (rt / 'sysbus').is_socket(),
                  'private dbus session and system sockets')

            # 2. Private virtual KWin parent (provides xdg_wm_base v6 + dmabuf headlessly)
            kwin = subprocess.Popen(
                ['/usr/bin/kwin_wayland', '--virtual', '--no-lockscreen',
                 '--width', '1920', '--height', '1080', '--socket', 'outer-0'],
                env=sys_env, stdout=open_log('kwin.log'), stderr=subprocess.STDOUT,
                start_new_session=True,
            )
            until(lambda: (rt / 'outer-0').is_socket(), 'private virtual kwin socket')

            # 3. Real Hyprland 0.57.2 with socket handover directly into zura-test.* runtime
            sock_path = rt / 'wayland-1'
            wl_sock = stack.enter_context(socket.socket(socket.AF_UNIX, socket.SOCK_STREAM))
            wl_sock.bind(str(sock_path))
            sock_path.chmod(0o600)
            wl_sock.listen(128)
            fd = wl_sock.fileno()

            bind_cmd = (
                f'env XDG_RUNTIME_DIR={shlex.quote(str(rt))} WAYLAND_DISPLAY=wayland-1 '
                f'{shlex.quote(str(rt / "bin/zura-test-settings"))}'
            )
            hypr_cfg = rt / 'home/hypr.lua'
            hypr_cfg.write_text(
                'hl.monitor({ output = "", mode = "1920x1080@60", position = "0x0", scale = 1 })\n'
                'hl.config({\n'
                '  debug = { enable_stdout_logs = true, disable_logs = false },\n'
                '  misc = {\n'
                '    disable_hyprland_logo = true,\n'
                '    disable_splash_rendering = true,\n'
                '    force_default_wallpaper = 0,\n'
                '    disable_hyprland_guiutils_check = true,\n'
                '  },\n'
                '  ecosystem = { no_update_news = true, no_donation_nag = true },\n'
                '  xwayland = { enabled = false },\n'
                '  animations = { enabled = false },\n'
                '})\n'
                f'hl.bind("SUPER + Escape", hl.dsp.exec_cmd({lua_escape(bind_cmd)}))\n',
                encoding='utf-8',
            )
            hypr_cfg.chmod(0o600)
            hypr_env = sys_env | {
                'XDG_RUNTIME_DIR': str(hrt),
                'WAYLAND_DISPLAY': str(rt / 'outer-0'),
            }
            hypr = subprocess.Popen(
                ['/usr/bin/Hyprland', '-c', str(hypr_cfg), '--socket', 'wayland-1', '--wayland-fd', str(fd)],
                env=hypr_env, pass_fds=(fd,), stdout=open_log('hypr.log'),
                stderr=subprocess.STDOUT, start_new_session=True,
            )
            wl_sock.close()

            def hypr_ready():
                if hypr.poll() is not None:
                    raise RuntimeError(f'nested Hyprland exited early ({hypr.returncode})')
                dirs = list((hrt / 'hypr').glob('*')) if (hrt / 'hypr').exists() else []
                return bool(dirs and (dirs[0] / '.socket.sock').is_socket())

            until(hypr_ready, 'nested Hyprland IPC socket')
            sig = next((hrt / 'hypr').iterdir()).name
            hyprctl_env = sys_env | {
                'XDG_RUNTIME_DIR': str(hrt),
                'HYPRLAND_INSTANCE_SIGNATURE': sig,
                'WAYLAND_DISPLAY': str(sock_path),
            }

            def hyprctl(*args):
                return json.loads(subprocess.check_output(
                    ['/usr/bin/hyprctl', *args, '-j'], env=hyprctl_env, text=True, timeout=4,
                ))

            until(lambda: any(m['width'] == 1920 and m['height'] == 1080 for m in hyprctl('monitors')),
                  'Hyprland 1920x1080 virtual monitor')

            # 4. Launch unmodified zura-rice-rs against private Hyprland (no host IPC vars!)
            shell_env = base_env | {'WAYLAND_DISPLAY': str(sock_path)}
            binary = shell_env['ZURA_BINARY']
            shell = subprocess.Popen(
                [binary], env=shell_env, stdout=open_log('shell.log'),
                stderr=subprocess.STDOUT, start_new_session=True,
            )

            def ctl(*args):
                return subprocess.check_output([binary, 'ctl', *args], env=shell_env, text=True, timeout=5).strip()

            def status():
                return ctl('status')

            def shot(name):
                path = out / f'{name}.png'
                subprocess.run(['/usr/bin/grim', str(path)], env=shell_env, check=True, timeout=5)
                return path

            def layer_namespaces():
                data = hyprctl('layers')
                names = {}
                for mon in data.values():
                    for level, items in mon.get('levels', {}).items():
                        for item in items:
                            names[item['namespace']] = (int(level), item['w'], item['h'])
                return names

            # Verify clock rendered, tiny-skia active, and zura-edge is 2px on real Hyprland
            def clock_rendered():
                if shell.poll() is not None:
                    raise RuntimeError(f'zura-rice-rs exited early ({shell.returncode})')
                p = shot('desktop')
                val = subprocess.check_output(
                    ['/usr/bin/magick', str(p), '-crop', '225x140+310+504', '-format', '%[fx:maxima>.5]', 'info:'],
                    env=sys_env, text=True, timeout=5,
                ).strip()
                return val == '1'

            until(clock_rendered, 'NoirClock rendered on nested Hyprland')
            assert 'renderer: iced_tiny_skia' in (out / 'shell.log').read_text()
            layers = layer_namespaces()
            assert 'zura-edge' in layers and layers['zura-edge'][1] == 2, f'unexpected Hyprland layers: {layers}'
            shot('hyprland-desktop')
            print(f'Hyprland desktop + 2px edge verified: {layers}', flush=True)

            # 5. Unique D-Bus ownership + independent wl-paste -> cliphist watcher on Hyprland
            bus_conn = dbus.bus.BusConnection(bus_addr)
            daemon = dbus.Interface(
                bus_conn.get_object('org.freedesktop.DBus', '/org/freedesktop/DBus'),
                'org.freedesktop.DBus',
            )
            for name in ('org.freedesktop.Notifications', 'org.kde.StatusNotifierWatcher'):
                until(lambda n=name: bool(daemon.NameHasOwner(n)), f'{name} owned on private bus')
                owner = str(daemon.GetNameOwner(name))
                assert int(daemon.GetConnectionUnixProcessID(owner)) == shell.pid
                assert [str(x) for x in daemon.ListQueuedOwners(name)] == [owner]

            subprocess.run(['/usr/bin/cliphist', 'store'], input=b'zura-hypr-seed', env=shell_env, check=True, timeout=3)
            watcher = subprocess.Popen(
                ['/usr/bin/wl-paste', '--type', 'text', '--watch', '/usr/bin/cliphist', 'store'],
                env=shell_env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True,
            )
            copier = None
            try:
                copier = subprocess.Popen(
                    ['/usr/bin/wl-copy', '--foreground', '--type', 'text/plain', 'zura-hyprland-clip'],
                    env=shell_env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True,
                )
                until(lambda: b'zura-hyprland-clip' in subprocess.check_output(
                    ['/usr/bin/cliphist', 'list'], env=shell_env, timeout=3),
                    'independent clipboard watcher on Hyprland')
                assert watcher.poll() is None
            finally:
                stop_group(copier)
                stop_group(watcher)
            print('Hyprland D-Bus ownership + independent clipboard watcher passed.', flush=True)

            # 6. Real Hyprland SUPER + Escape keybind + immediate keyboard focus (Tab -> Tab -> Escape)
            def wtype(*args):
                subprocess.run(['/usr/bin/wtype', '-s', '250', *args], env=shell_env, check=True, timeout=5)

            wtype('-M', 'logo', '-k', 'Escape', '-m', 'logo')
            until(lambda: 'settings=true page=wallpaper' in status() and 'zura-settings' in layer_namespaces(),
                  'Hyprland SUPER+Escape opened Settings')
            shot('hyprland-settings')
            wtype('-k', 'Tab')
            until(lambda: 'settings=true page=sidebar' in status(), 'first-keystroke Tab -> Sidebar on Hyprland')
            wtype('-k', 'Tab')
            until(lambda: 'settings=true page=session' in status(), 'Tab -> Session on Hyprland')
            wtype('-k', 'Escape')
            until(lambda: 'settings=false' in status() and 'zura-settings' not in layer_namespaces(),
                  'Escape dismissed Settings on Hyprland')
            print('Hyprland SUPER+Escape bind and keyboard focus verified.', flush=True)

            # 7. Real playerctl + native Left Sidebar MPRIS2 + Right Sidebar + close-before-capture
            mpris_log = rt / 'mpris-log'
            mpris = subprocess.Popen(
                [sys.executable, 'tests/mpris_fixture.py'],
                env=shell_env, cwd=root, start_new_session=True,
            )
            until(lambda: mpris_log.exists() and 'ready' in mpris_log.read_text(), 'private MPRIS player ready')
            title = subprocess.check_output(
                ['/usr/bin/playerctl', '-p', 'zuratest', 'metadata', 'title'],
                env=sys_env, text=True, timeout=4,
            ).strip()
            assert title == 'Noir Horizon', f'unexpected playerctl title: {title!r}'

            assert ctl('sidebar-left') == 'ok'
            until(lambda: 'left=true' in status() and 'zura-sidebar-left' in layer_namespaces(),
                  'Left Sidebar mapped on Hyprland')
            wtype('-k', 'Tab')
            time.sleep(.25)
            shot('hyprland-left-media')

            assert ctl('sidebar-right') == 'ok'
            until(lambda: 'left=false right=true' in status() and 'zura-sidebar-right' in layer_namespaces(),
                  'Right Sidebar exclusive on Hyprland')
            time.sleep(.25)
            shot('hyprland-right')

            cap_log = rt / 'capture-log'
            if cap_log.exists():
                cap_log.unlink()
            assert ctl('snip') == 'ok'
            until(lambda: cap_log.exists() and 'snip:' in cap_log.read_text() and 'capture=false' in status(),
                  'close-before-capture on Hyprland')
            print('Hyprland sidebars, real playerctl + MPRIS2, and close-before-capture verified.', flush=True)

            # 8. Independent hypridle + hyprlock on nested Hyprland surviving shell stop
            idle_fired = rt / 'idle-fired'
            lock_conf = rt / 'home/hyprlock.conf'
            lock_conf.write_text(
                'general { hide_cursor = true }\n'
                'background { monitor = \n color = rgb(5, 5, 5) }\n',
                encoding='utf-8',
            )
            lock_conf.chmod(0o600)
            idle_conf = rt / 'home/hypridle.conf'
            idle_conf.write_text(
                f'listener {{\n  timeout = 2\n  on-timeout = touch {shlex.quote(str(idle_fired))}\n}}\n',
                encoding='utf-8',
            )
            idle_conf.chmod(0o600)
            idle = subprocess.Popen(
                ['/usr/bin/hypridle', '-c', str(idle_conf)],
                env=shell_env, stdout=open_log('hypridle.log'),
                stderr=subprocess.STDOUT, start_new_session=True,
            )

            def idle_ready():
                if idle.poll() is not None:
                    raise RuntimeError(f'hypridle exited early ({idle.returncode})')
                return idle_fired.exists()

            until(idle_ready, 'hypridle 2s timeout via Hyprland ext_idle_notify_v1', limit=10)

            lock = subprocess.Popen(
                ['/usr/bin/hyprlock', '-c', str(lock_conf), '--immediate-render', '--no-fade-in', '--grace', '60'],
                env=shell_env, stdout=open_log('hyprlock.log'),
                stderr=subprocess.STDOUT, start_new_session=True,
            )

            def lock_ready():
                if lock.poll() is not None:
                    raise RuntimeError(f'hyprlock exited early ({lock.returncode})')
                return 'ext_session_lock_manager_v1' in (out / 'hyprlock.log').read_text(errors='ignore')

            until(lock_ready, 'hyprlock bound ext_session_lock_manager_v1 on Hyprland')
            time.sleep(.4)
            assert lock.poll() is None, 'hyprlock exited prematurely'

            # Stop zura-rice-rs and confirm hyprlock remains active independently!
            stop_group(shell)
            shell = None
            time.sleep(.6)
            assert lock.poll() is None, 'hyprlock died when zura-rice-rs stopped'
            print('Independent hypridle + hyprlock (surviving shell stop) verified on Hyprland 0.57.2.', flush=True)
            print('All Checkpoint 5 nested Hyprland checks passed.', flush=True)
        finally:
            if bus_conn is not None:
                bus_conn.close()
            for proc in (lock, idle, mpris, shell, hypr, kwin, sysbus, bus):
                stop_group(proc)


if __name__ == '__main__':
    main()
