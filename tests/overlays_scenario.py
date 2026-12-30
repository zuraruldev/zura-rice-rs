"""Isolated end-to-end verification for Checkpoint 2 daily overlays."""
import json
import os
from pathlib import Path
import subprocess
import time

import dbus

OUT = Path(os.environ['ZURA_OUT'])
RUNTIME = Path(os.environ['XDG_RUNTIME_DIR'])
BINARY = os.environ['ZURA_BINARY']


def ctl(*args):
    return subprocess.check_output([BINARY, 'ctl', *args], text=True).strip()


def status():
    return ctl('status')


def until(predicate, label, limit=15):
    deadline = time.monotonic() + limit
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.04)
    raise AssertionError(f'{label}; status={status()}')


def type_keys(*args):
    subprocess.run(['wtype', '-s', '350', *args], check=True)


def capture(name):
    path = OUT / f'{name}.png'
    subprocess.run(['grim', str(path)], check=True)
    return path


def has_surface_pixels(geom, color_bytes, count=20):
    frame = subprocess.check_output(['grim', '-g', geom, '-t', 'ppm', '-'])
    # Strip the 3-line P6 PPM header (magic, width height, maxval) and scan 3-byte aligned RGB triples.
    idx = 0
    for _ in range(3):
        idx = frame.index(b'\n', idx) + 1
    pixels = memoryview(frame)[idx:]
    matched = sum(1 for off in range(0, len(pixels) - 2, 3) if pixels[off:off + 3] == color_bytes)
    return matched >= count


def prepare_private_app():
    apps_dir = Path(os.environ['XDG_DATA_HOME']) / 'applications'
    apps_dir.mkdir(parents=True, exist_ok=True)
    marker = OUT / 'app-launched'
    script = Path(os.environ['HOME']) / 'zura-test-app.sh'
    script.write_text(f'#!/bin/sh\necho ok > "{marker}"\n', encoding='utf-8')
    script.chmod(0o700)
    desktop = apps_dir / 'zura-test-app.desktop'
    desktop.write_text(
        '[Desktop Entry]\n'
        'Type=Application\n'
        'Name=ZuraTestApp\n'
        'GenericName=Synthetic Verification App\n'
        f'Exec={script} %u\n'
        'Terminal=false\n',
        encoding='utf-8',
    )
    return marker


def seed_private_cliphist():
    for text in ('zura-clip-alpha', 'zura-clip-beta'):
        subprocess.run(['cliphist', 'store'], input=text.encode(), check=True)


def run_osd_checks():
    assert ctl('osd', 'volume', '65') == 'ok'
    until(lambda: 'osd=true' in status() and has_surface_pixels('830,34 260x44', b'\xeb\xeb\xeb', 50),
          'volume osd visible')
    capture('osd-volume')
    assert ctl('osd', 'volume', '65', 'muted') == 'ok'
    until(lambda: has_surface_pixels('830,34 260x44', b'\xff\x6b\x6b', 40), 'muted osd color')
    assert ctl('osd', 'brightness', '40') == 'ok'
    until(lambda: 'osd=true' in status() and not has_surface_pixels('830,34 260x44', b'\xff\x6b\x6b', 10),
          'brightness osd rendered')
    capture('osd-brightness')
    until(lambda: 'osd=false' in status(), 'osd auto-hide', limit=8)


def run_notification_checks():
    bus = dbus.SessionBus()
    proxy = bus.get_object('org.freedesktop.Notifications', '/org/freedesktop/Notifications')
    iface = dbus.Interface(proxy, 'org.freedesktop.Notifications')
    name, vendor, _ver, spec = iface.GetServerInformation()
    assert str(name) == 'zura-rice-rs' and str(vendor) == 'zura-rice-rs' and str(spec) == '1.2'
    caps = [str(c) for c in iface.GetCapabilities()]
    assert 'body' in caps and 'actions' in caps

    id1 = int(iface.Notify(
        'TestApp', dbus.UInt32(0), '', 'Build Complete',
        'Isolated notification body text',
        dbus.Array(['open', 'Open'], signature='s'),
        dbus.Dictionary({'urgency': dbus.Byte(1)}, signature='sv'),
        dbus.Int32(30000),
    ))
    img_pixels = dbus.ByteArray(bytes([235, 235, 235, 255]) * 16)
    img_hint = dbus.Struct(
        (dbus.Int32(4), dbus.Int32(4), dbus.Int32(16), dbus.Boolean(True),
         dbus.Int32(8), dbus.Int32(4), img_pixels),
        signature='iiibiiay',
    )
    id2 = int(iface.Notify(
        'UrgentApp', dbus.UInt32(0), '', 'Critical Alert',
        'Persistent OLED critical card',
        dbus.Array([], signature='s'),
        dbus.Dictionary({'urgency': dbus.Byte(2), 'image-data': img_hint}, signature='sv'),
        dbus.Int32(-1),
    ))
    assert id1 > 0 and id2 > id1
    until(lambda: 'notifications=2' in status()
          and has_surface_pixels('1560,20 340x180', b'\xff\x6b\x6b', 20),
          'notification popups visible')
    capture('notifications')

    replaced = int(iface.Notify(
        'TestApp', dbus.UInt32(id1), '', 'Build Updated',
        'Replaced cleanly in place',
        dbus.Array([], signature='s'),
        dbus.Dictionary({'urgency': dbus.Byte(1)}, signature='sv'),
        dbus.Int32(30000),
    ))
    assert replaced == id1
    assert 'notifications=2' in status()

    monitor = subprocess.Popen(
        [
            'gdbus', 'monitor', '--session',
            '--dest', 'org.freedesktop.Notifications',
            '--object-path', '/org/freedesktop/Notifications',
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    time.sleep(.2)
    try:
        iface.CloseNotification(dbus.UInt32(id1))
        until(lambda: 'notifications=1' in status(), 'notification closed via dbus')
        assert ctl('clear-notifications') == 'ok'
        until(lambda: 'notifications=0' in status(), 'notifications cleared')
        time.sleep(.2)
    finally:
        monitor.terminate()
        signals_out, _ = monitor.communicate(timeout=3)
    assert f'NotificationClosed (uint32 {id1}, uint32 3)' in signals_out, \
        f'missing NotificationClosed for id1: {signals_out!r}'
    assert f'NotificationClosed (uint32 {id2}, uint32 2)' in signals_out, \
        f'missing NotificationClosed for id2: {signals_out!r}'


def run_launcher_checks(marker):
    assert ctl('launcher') == 'ok'
    until(lambda: 'search=true mode=Apps' in status()
          and has_surface_pixels('700,120 520x420', b'\x0a\x0a\x0a', 500),
          'launcher visible')
    time.sleep(.25)
    type_keys('ZuraTestApp')
    time.sleep(.25)
    capture('launcher')
    type_keys('-k', 'Return')
    until(lambda: marker.exists() and 'search=false' in status(), 'desktop app launched')
    assert marker.read_text().strip() == 'ok'


def run_clipboard_checks():
    assert ctl('clipboard') == 'ok'
    until(lambda: 'search=true mode=Clipboard' in status()
          and has_surface_pixels('700,120 520x420', b'\x0a\x0a\x0a', 500),
          'clipboard visible')
    time.sleep(.25)
    capture('clipboard')
    type_keys('-k', 'Down', '-k', 'Return')
    until(lambda: 'search=false' in status(), 'clipboard closed after selection')
    until(lambda: subprocess.run(['wl-paste', '-n'], capture_output=True, text=True).stdout == 'zura-clip-alpha',
          'wl-paste matches selected cliphist entry')

    shell_log = (OUT / 'shell.log').read_text(errors='ignore')
    assert 'zura-clip-alpha' not in shell_log and 'zura-clip-beta' not in shell_log, \
        'clipboard contents leaked into shell log'

    assert ctl('clipboard') == 'ok'
    until(lambda: 'search=true mode=Clipboard' in status(), 'clipboard reopened for delete')
    time.sleep(.25)
    type_keys('-M', 'shift', '-k', 'Delete', '-m', 'shift')
    until(lambda: len(subprocess.check_output(['cliphist', 'list'], text=True).splitlines()) == 1,
          'cliphist delete removed entry')
    type_keys('-k', 'Escape')
    until(lambda: 'search=false' in status(), 'clipboard dismissed on Escape')

    # Verify Tab cycles search modes cleanly (Apps -> Clipboard -> Emoji)
    assert ctl('launcher') == 'ok'
    until(lambda: 'search=true mode=Apps' in status(), 'launcher open for Tab cycle')
    time.sleep(.25)
    type_keys('-k', 'Tab')
    until(lambda: 'search=true mode=Clipboard' in status(), 'Tab switched Apps -> Clipboard')
    type_keys('-k', 'Tab')
    until(lambda: 'search=true mode=Emoji' in status()
          and has_surface_pixels('848,118 57x42', bytes.fromhex('ebebeb'), 400),
          'Tab switched Clipboard -> Emoji and rendered the active tab')
    type_keys('-k', 'Escape')
    until(lambda: 'search=false' in status(), 'closed after Tab cycle')


def run_emoji_checks():
    assert ctl('emoji') == 'ok'
    until(lambda: 'search=true mode=Emoji' in status()
          and has_surface_pixels('700,120 520x420', b'\x0a\x0a\x0a', 500),
          'emoji picker visible')
    time.sleep(.25)
    type_keys('crab')
    time.sleep(.25)
    capture('emoji')
    type_keys('-k', 'Return')
    until(lambda: 'search=false' in status(), 'emoji closed on selection')
    until(lambda: subprocess.run(['wl-paste', '-n'], capture_output=True, text=True).stdout == '🦀',
          'wl-paste matches selected emoji')


def run_capture_checks():
    bus = dbus.SessionBus()
    proxy = bus.get_object('org.freedesktop.Notifications', '/org/freedesktop/Notifications')
    iface = dbus.Interface(proxy, 'org.freedesktop.Notifications')
    iface.Notify('PreSnip', dbus.UInt32(0), '', 'Must close', '', dbus.Array([], signature='s'),
                 dbus.Dictionary({}, signature='sv'), dbus.Int32(30000))
    assert ctl('launcher') == 'ok'
    assert ctl('osd', 'volume', '80') == 'ok'
    until(lambda: 'search=true' in status() and 'osd=true' in status() and 'notifications=1' in status(),
          'all overlays open before snip')

    log_path = RUNTIME / 'capture-log'
    assert ctl('snip') == 'ok'
    until(lambda: log_path.exists() and any(l.startswith('snip:') for l in log_path.read_text().splitlines()),
          'snip probe executed after closing overlays')
    until(lambda: 'capture=false' in status(), 'snip finished cleanly')

    assert ctl('emoji') == 'ok'
    until(lambda: 'search=true mode=Emoji' in status(), 'emoji open before color picker')
    assert ctl('color-picker') == 'ok'
    until(lambda: any(l.startswith('picker:') for l in log_path.read_text().splitlines()),
          'color picker probe executed after closing overlays')
    until(lambda: 'capture=false' in status(), 'color picker finished cleanly')


def run_overlays():
    marker = prepare_private_app()
    seed_private_cliphist()
    assert status() == (
        'search=false mode=Apps osd=false notifications=0 '
        'popup=false left=false right=false dnd=false capture=false '
        'settings=false page=none confirm=none'
    )
    run_osd_checks()
    run_notification_checks()
    run_launcher_checks(marker)
    run_clipboard_checks()
    run_emoji_checks()
    run_capture_checks()
    print('All Checkpoint 2 overlay checks passed.')


def run_overlays_bench():
    from measure import record
    pid = int(os.environ['ZURA_PID'])
    out_file = OUT / 'overlays-benchmark.jsonl'
    seed_private_cliphist()
    prepare_private_app()

    def report(phase, metrics):
        line = json.dumps({'phase': phase, **metrics})
        print(line, flush=True)
        with out_file.open('a', encoding='utf-8') as stream:
            print(line, file=stream)

    report('warmup', record(pid, 5, .25))
    idle_before = record(pid, 60, 1)
    report('idle-before', idle_before)

    bus = dbus.SessionBus()
    proxy = bus.get_object('org.freedesktop.Notifications', '/org/freedesktop/Notifications')
    iface = dbus.Interface(proxy, 'org.freedesktop.Notifications')
    for i in range(25):
        for mode in ('launcher', 'clipboard', 'emoji'):
            ctl(mode)
            until(lambda: 'search=true' in status(), f'open {mode}')
            ctl('close')
            until(lambda: 'search=false' in status(), f'close {mode}')
        ctl('osd', 'volume', str((i * 4) % 100))
        ctl('osd', 'brightness', str((i * 3) % 100))
        nid = int(iface.Notify(
            'Bench', dbus.UInt32(0), '', f'Cycle {i}', 'Overlay memory test',
            dbus.Array([], signature='s'), dbus.Dictionary({}, signature='sv'), dbus.Int32(5000),
        ))
        iface.CloseNotification(dbus.UInt32(nid))
    ctl('close')
    until(lambda: 'search=false' in status() and 'osd=false' in status() and 'notifications=0' in status(),
          'overlays settled after cycles')

    time.sleep(3)
    idle_after = record(pid, 60, 1)
    report('idle-after-cycles', idle_after)
    if not (idle_before['pss_mib'] < 150 and idle_after['pss_mib'] < 150
            and idle_before['cpu_percent'] < 1 and idle_after['cpu_percent'] < 1):
        raise RuntimeError('Checkpoint 2 memory/CPU budget exceeded')
    print('Checkpoint 2 overlay benchmark passed.')
