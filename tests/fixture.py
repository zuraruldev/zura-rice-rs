"""A disposable StatusNotifierItem with a real DBusMenu on a private bus."""
import os
from pathlib import Path

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

SNI = 'org.kde.StatusNotifierItem'
MENU = 'com.canonical.dbusmenu'
PROPS = 'org.freedesktop.DBus.Properties'
WATCHER = 'org.kde.StatusNotifierWatcher'
ITEM_PATH = '/Custom/Item'
MENU_PATH = '/Custom/Menu'


def entry(key, props, children=()):
    return dbus.Struct((dbus.Int32(key), dbus.Dictionary(props, signature='sv'),
                        dbus.Array(children, signature='v')), signature='ia{sv}av')


class Peer(dbus.service.Object):
    def __init__(self, bus, path, loop):
        super().__init__(bus, path)
        self.loop = loop
        self.rev = 1
        self.events = Path(os.environ['ZURA_OUT']) / 'events'

    def record(self, value):
        with self.events.open('a', encoding='utf-8') as stream:
            print(value, file=stream)

    @dbus.service.method(PROPS, in_signature='s', out_signature='a{sv}')
    def GetAll(self, interface):
        if interface != SNI:
            return {}
        pixmap = dbus.ByteArray(bytes([255, 0, 220, 180]) * 24 * 16)
        return {'Id': 'Test', 'Title': 'Test', 'Status': 'Active',
                'Category': 'ApplicationStatus', 'ItemIsMenu': False,
                'IconPixmap': dbus.Array([(24, 16, pixmap)], signature='(iiay)'),
                'Menu': dbus.ObjectPath(MENU_PATH)}

    @dbus.service.method(PROPS, in_signature='ss', out_signature='v')
    def Get(self, interface, name):
        return self.GetAll(interface)[name]

    @dbus.service.method(SNI, in_signature='ii', out_signature='')
    def Activate(self, x, y):
        self.record('primary')

    @dbus.service.signal(MENU, signature='ui')
    def LayoutUpdated(self, revision, parent):
        pass

    @dbus.service.method(MENU, in_signature='i', out_signature='b')
    def AboutToShow(self, key):
        self.record(f'open {key}')
        if key == 2 and self.rev == 1:
            self.rev = 2
            # This peer requests a refresh without a LayoutUpdated signal.
            return True
        return False

    @dbus.service.method(MENU, in_signature='iias', out_signature='u(ia{sv}av)')
    def GetLayout(self, parent, depth, names):
        self.record('layout')
        rows = [entry(1, {'label': 'Disabled', 'enabled': False}),
                entry(2, {'label': 'Options', 'children-display': 'submenu'},
                      [] if self.rev == 1 else [entry(3, {'label': 'Checked', 'toggle-type': 'checkmark',
                                 'toggle-state': dbus.Int32(1)})]),
                entry(4, {'type': 'separator'}),
                entry(40 + self.rev, {'label': 'Quit test app'})]
        return self.rev, entry(0, {}, rows)

    @dbus.service.method(MENU, in_signature='isvu', out_signature='')
    def Event(self, key, action, data, timestamp):
        self.record(f'{action} {key}')
        if action == 'clicked' and key == 40 + self.rev:
            GLib.idle_add(self.loop.quit)


def main():
    runtime = Path(os.environ['XDG_RUNTIME_DIR'])
    if not runtime.name.startswith('zura-test.') or os.environ['DBUS_SESSION_BUS_ADDRESS'] != f'unix:path={runtime}/bus':
        raise RuntimeError('private test bus required')
    DBusGMainLoop(set_as_default=True)
    loop = GLib.MainLoop()
    bus = dbus.SessionBus()
    peers = [Peer(bus, path, loop) for path in (ITEM_PATH, MENU_PATH)]
    watcher = dbus.Interface(bus.get_object(WATCHER, '/StatusNotifierWatcher'), WATCHER)
    watcher.RegisterStatusNotifierItem(ITEM_PATH)
    peers[0].record('registered')
    loop.run()


if __name__ == '__main__':
    main()
