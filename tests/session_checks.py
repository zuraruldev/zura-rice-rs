"""Exercise desktop services only on the temporary session and its cache."""
import os
from pathlib import Path
import subprocess

import dbus


def check_services():
    from overlays_scenario import until
    from scenario import child_process

    runtime = Path(os.environ['XDG_RUNTIME_DIR'])
    cache = runtime / 'cache'
    if not (runtime.name.startswith('zura-test.')
            and Path(os.environ['WAYLAND_DISPLAY']).parent == runtime
            and os.environ['DBUS_SESSION_BUS_ADDRESS'] == f'unix:path={runtime}/bus'
            and Path(os.environ['XDG_CACHE_HOME']).resolve() == cache
            and Path(os.environ['HOME']).resolve() == runtime / 'home'):
        raise RuntimeError('private display, session and clipboard required')

    bus = dbus.SessionBus()
    daemon = dbus.Interface(bus.get_object('org.freedesktop.DBus', '/org/freedesktop/DBus'),
                            'org.freedesktop.DBus')
    shell = int(os.environ['ZURA_PID'])
    for name in ('org.freedesktop.Notifications', 'org.kde.StatusNotifierWatcher'):
        until(lambda: bus.name_has_owner(name), f'{name} acquired')
        owner = bus.get_name_owner(name)
        assert int(daemon.GetConnectionUnixProcessID(owner)) == shell
        assert list(daemon.ListQueuedOwners(name)) == [owner]

    # An empty history has no database yet; seed it before observing the watcher.
    subprocess.run(['cliphist', 'store'], input=b'zura-initial-entry', check=True, timeout=2)
    marker = b'zura-disposable-clipboard'
    with child_process(['wl-paste', '--type', 'text', '--watch', 'cliphist', 'store']) as watcher:
        with child_process(['wl-copy', '--foreground', '--type', 'text/plain', marker.decode()]):
            until(lambda: marker in subprocess.check_output(['cliphist', 'list'], timeout=2),
                  'independent clipboard watcher stored private text')
            assert watcher.poll() is None
    print('Private notification and tray ownership and clipboard watcher passed.')
