"""Isolated end-to-end verification and benchmark for Checkpoint 3 sidebars."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import dbus

OUT = Path(os.environ['ZURA_OUT'])
IPC = Path(os.environ['ZURA_IPC'])
RUNTIME = Path(os.environ['XDG_RUNTIME_DIR'])
BINARY = os.environ['ZURA_BINARY']
STUBS = RUNTIME / 'stubs'


def ctl(*args):
    return subprocess.check_output([BINARY, 'ctl', *args], text=True).strip()


def status():
    return ctl('status')


def sway(command):
    subprocess.run(['swaymsg', '-s', str(IPC), '-q', command], check=True)


def click_at(x, y, *, hover_ready=None):
    sway(f'seat seat0 cursor set {x} {y}')
    if hover_ready:
        until(hover_ready, 'button rendered under pointer')
    else:
        time.sleep(.08)
    sway('seat seat0 cursor press button1')
    sway('seat seat0 cursor release button1')


def type_keys(*args):
    subprocess.run(['wtype', '-s', '350', *args], check=True)


def capture(name):
    path = OUT / f'{name}.png'
    subprocess.run(['grim', str(path)], check=True)
    return path


def has_surface_pixels(geom, color_bytes, count=20):
    frame = subprocess.check_output(['grim', '-g', geom, '-t', 'ppm', '-'])
    idx = 0
    for _ in range(3):
        idx = frame.index(b'\n', idx) + 1
    pixels = memoryview(frame)[idx:]
    matched = sum(1 for off in range(0, len(pixels) - 2, 3) if pixels[off:off + 3] == color_bytes)
    return matched >= count


def until(predicate, label, limit=15):
    deadline = time.monotonic() + limit
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.04)
    raise AssertionError(f'{label}; status={status()}')


@contextmanager
def mpris_player():
    log = RUNTIME / 'mpris-log'
    if log.exists():
        log.unlink()
    proc = subprocess.Popen([sys.executable, 'tests/mpris_fixture.py'])
    try:
        until(lambda: log.exists() and 'ready' in log.read_text(), 'mpris fixture ready')
        yield log
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=3)


def has_inhibit_child():
    shell_pid = os.environ.get('ZURA_PID')
    if not shell_pid:
        return False
    for entry in Path('/proc').iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if f'PPid:\t{shell_pid}\n' not in (entry / 'status').read_text(encoding='utf-8'):
                continue
            cmd = (entry / 'cmdline').read_bytes().split(b'\x00')
            if cmd[:2] == [b'/usr/bin/sleep', b'300']:
                return True
        except OSError:
            continue
    return False


def run_sidebars():
    with mpris_player() as mpris_log:
        # 1. Left Sidebar (Home + Media via native MPRIS)
        assert ctl('sidebar-left') == 'ok'
        until(lambda: 'left=true' in status()
              and has_surface_pixels('20,20 350x400', b'\x0a\x0a\x0a', 500),
              'left sidebar visible')
        time.sleep(.35)
        capture('sidebar-left-home')

        # Switch to Media page with Tab (retry if debug binary was still mapping keyboard focus)
        def switch_to_media():
            if has_surface_pixels('95,22 70x30', b'\xeb\xeb\xeb', 200):
                return True
            type_keys('-k', 'Tab')
            time.sleep(.25)
            return has_surface_pixels('95,22 70x30', b'\xeb\xeb\xeb', 200)

        until(switch_to_media, 'left sidebar switched to Media tab')
        until(lambda: has_surface_pixels('90,224 80x34', b'\xeb\xeb\xeb', 300),
              'MPRIS Pause button rendered')
        capture('sidebar-left-media')

        # Click PlayPause button (approx x=122, y=242 inside 10..390 left panel)
        click_at(125, 240, hover_ready=lambda: has_surface_pixels(
            '90,224 80x34', bytes.fromhex('f5f5f5'), 300))
        until(lambda: 'PlayPause:Paused' in mpris_log.read_text(),
              'MPRIS PlayPause invoked from Left Sidebar Media page')
        click_at(198, 240)
        until(lambda: 'Next:OLED Drift' in mpris_log.read_text(),
              'MPRIS Next invoked from Left Sidebar Media page')

        # 2. Opening Right Sidebar closes Left Sidebar (mutual exclusivity)
        bus = dbus.SessionBus()
        proxy = bus.get_object('org.freedesktop.Notifications', '/org/freedesktop/Notifications')
        iface = dbus.Interface(proxy, 'org.freedesktop.Notifications')
        iface.Notify(
            'ZuraBuild', dbus.UInt32(0), '', 'Checkpoint 3 Ready',
            'Notification appears in the Right Sidebar center',
            dbus.Array([], signature='s'),
            dbus.Dictionary({'urgency': dbus.Byte(1)}, signature='sv'),
            dbus.Int32(15000),
        )
        until(lambda: 'notifications=1' in status(), 'initial notification arrived')

        assert ctl('sidebar-right') == 'ok'
        until(lambda: 'left=false right=true' in status()
              and has_surface_pixels('1530,20 360x500', b'\x0a\x0a\x0a', 500),
              'right sidebar visible and left sidebar closed')
        time.sleep(.35)
        capture('sidebar-right')

        # 3. Do Not Disturb suppresses popups while recording history
        assert ctl('dnd') == 'on'
        until(lambda: 'dnd=true' in status() and 'notifications=0' in status(),
              'DND enabled and floating popups dismissed')
        iface.Notify(
            'QuietApp', dbus.UInt32(0), '', 'Silent Alert',
            'Recorded in notification center only',
            dbus.Array([], signature='s'),
            dbus.Dictionary({'urgency': dbus.Byte(2)}, signature='sv'),
            dbus.Int32(-1),
        )
        time.sleep(.25)
        assert 'notifications=0' in status() and 'dnd=true' in status(), \
            f'DND failed to suppress popup: {status()}'
        capture('sidebar-right-dnd')

        # 4. Quick Toggles mutate isolated stubs (never host hardware)
        # Click Wi-Fi toggle (top-left tile inside right sidebar x=1520..1910)
        click_at(1610, 120)
        until(lambda: (STUBS / 'wifi').read_text().strip() == 'disabled',
              'wifi toggle updated isolated stub')
        # Click Bluetooth toggle (top-right tile)
        click_at(1800, 120)
        until(lambda: (STUBS / 'bt').read_text().strip() == 'no',
              'bluetooth toggle updated isolated stub')
        # Click Night Light toggle (row 3 left tile)
        click_at(1610, 218)
        until(lambda: (STUBS / 'night_light').read_text().strip() == 'on',
              'night light toggle updated isolated stub')
        # Click Caffeine toggle (row 2 left tile) twice: starts and cleanly stops+reaps inhibit child
        click_at(1610, 174)
        time.sleep(.15)
        sway('seat seat0 cursor set 960 540')
        time.sleep(.25)
        capture('after-caffeine')
        until(lambda: has_surface_pixels('1540,158 150x34', b'\xeb\xeb\xeb', 500)
              and has_inhibit_child(),
              'caffeine toggle lit active and spawned inhibit child')
        click_at(1610, 174)
        time.sleep(.15)
        sway('seat seat0 cursor set 960 540')
        until(lambda: not has_surface_pixels('1540,158 150x34', b'\xeb\xeb\xeb', 500)
              and not has_inhibit_child(),
              'caffeine toggle turned off and reaped inhibit child')

        # 5. Clicking Right Sidebar Screen Snip tile closes Right Sidebar before capture executes
        cap_log = RUNTIME / 'capture-log'
        if cap_log.exists():
            cap_log.unlink()
        click_at(1710, 286)
        until(lambda: cap_log.exists() and any(l.startswith('snip:') for l in cap_log.read_text().splitlines()),
              'snip tile observed right sidebar closed')
        until(lambda: 'capture=false' in status() and 'right=false' in status(),
              'snip tile capture finished cleanly')

        # 5b. IPC snip also closes reopened Right Sidebar cleanly
        assert ctl('sidebar-right') == 'ok'
        until(lambda: 'right=true' in status(), 'reopened right sidebar before IPC snip')
        cap_log.unlink()
        assert ctl('snip') == 'ok'
        until(lambda: cap_log.exists() and any(l.startswith('snip:') for l in cap_log.read_text().splitlines()),
              'IPC snip observed right sidebar closed')
        until(lambda: 'capture=false' in status(), 'IPC snip capture finished cleanly')

        # 6. Escape dismisses Right Sidebar
        assert ctl('sidebar-right') == 'ok'
        until(lambda: 'right=true' in status(), 'reopened right sidebar')
        time.sleep(.2)
        type_keys('-k', 'Escape')
        until(lambda: 'right=false' in status(), 'Escape dismissed right sidebar')
        assert ctl('dnd') == 'off'

    print('All Checkpoint 3 sidebar checks passed.')


def run_sidebars_bench():
    from measure import record
    pid = int(os.environ['ZURA_PID'])
    out_file = OUT / 'sidebars-benchmark.jsonl'

    def report(phase, metrics):
        line = json.dumps({'phase': phase, **metrics})
        print(line, flush=True)
        with out_file.open('a', encoding='utf-8') as stream:
            print(line, file=stream)

    with mpris_player():
        report('warmup', record(pid, 5, .25))
        idle_before = record(pid, 60, 1)
        report('idle-before', idle_before)

        bus = dbus.SessionBus()
        proxy = bus.get_object('org.freedesktop.Notifications', '/org/freedesktop/Notifications')
        iface = dbus.Interface(proxy, 'org.freedesktop.Notifications')
        for i in range(25):
            ctl('sidebar-left')
            until(lambda: 'left=true' in status(), f'open left {i}')
            ctl('sidebar-right')
            until(lambda: 'right=true' in status(), f'open right {i}')
            iface.Notify(
                'Bench', dbus.UInt32(0), '', f'Sidebar cycle {i}', 'Memory check',
                dbus.Array([], signature='s'), dbus.Dictionary({}, signature='sv'), dbus.Int32(2000),
            )
            ctl('close')
            until(lambda: 'left=false right=false' in status(), f'close sidebars {i}')
        ctl('clear-notifications')
        until(lambda: 'notifications=0' in status(), 'notifications cleared')

        time.sleep(3)
        idle_after = record(pid, 60, 1)
        report('idle-after-cycles', idle_after)
        if not (idle_before['pss_mib'] < 150 and idle_after['pss_mib'] < 150
                and idle_before['cpu_percent'] < 1 and idle_after['cpu_percent'] < 1):
            raise RuntimeError('Checkpoint 3 memory/CPU budget exceeded')
    print('Checkpoint 3 sidebar benchmark passed.')
