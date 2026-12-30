"""Synthetic MPRIS2 player on the isolated private session D-Bus."""
import os
from pathlib import Path
import signal

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

BUS_NAME = 'org.mpris.MediaPlayer2.zuratest'
OBJECT_PATH = '/org/mpris/MediaPlayer2'
ROOT_IFACE = 'org.mpris.MediaPlayer2'
PLAYER_IFACE = 'org.mpris.MediaPlayer2.Player'
PROPS_IFACE = 'org.freedesktop.DBus.Properties'

RUNTIME = Path(os.environ['XDG_RUNTIME_DIR'])
LOG_PATH = RUNTIME / 'mpris-log'


def verify_private_session():
    if not RUNTIME.name.startswith('zura-test.'):
        raise SystemExit('refusing to run mpris_fixture outside isolated zura-test runtime')
    expected_bus = f'unix:path={RUNTIME}/bus'
    if os.environ.get('DBUS_SESSION_BUS_ADDRESS') != expected_bus:
        raise SystemExit('refusing to bind mpris_fixture on non-private D-Bus session')


def record(event):
    with LOG_PATH.open('a', encoding='utf-8') as stream:
        print(event, file=stream, flush=True)


class SynthPlayer(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(bus, OBJECT_PATH)
        self.tracks = [
            ('Noir Horizon', ['Teto Synth'], 'Pitch Black', dbus.Int64(240_000_000)),
            ('OLED Drift', ['Zura Lab'], 'Monochrome', dbus.Int64(195_000_000)),
        ]
        self.index = 0
        self.status = 'Playing'
        self.position = dbus.Int64(84_000_000)

    def _metadata(self):
        title, artist, album, length = self.tracks[self.index]
        return dbus.Dictionary(
            {
                'mpris:trackid': dbus.ObjectPath(f'/org/mpris/MediaPlayer2/Track/{self.index}'),
                'xesam:title': dbus.String(title),
                'xesam:artist': dbus.Array([dbus.String(a) for a in artist], signature='s'),
                'xesam:album': dbus.String(album),
                'mpris:length': length,
            },
            signature='sv',
        )

    @dbus.service.method(PROPS_IFACE, in_signature='ss', out_signature='v')
    def Get(self, iface, prop):
        if iface == ROOT_IFACE and prop == 'Identity':
            return dbus.String('ZuraSynthPlayer')
        if iface == PLAYER_IFACE:
            if prop == 'PlaybackStatus':
                return dbus.String(self.status)
            if prop == 'Metadata':
                return self._metadata()
            if prop == 'Position':
                return self.position
            if prop in ('CanControl', 'CanPlay', 'CanPause', 'CanGoNext', 'CanGoPrevious'):
                return dbus.Boolean(True)
        raise dbus.exceptions.DBusException(f'Unknown property {iface}.{prop}')

    @dbus.service.method(PROPS_IFACE, in_signature='s', out_signature='a{sv}')
    def GetAll(self, iface):
        if iface == ROOT_IFACE:
            return dbus.Dictionary({'Identity': dbus.String('ZuraSynthPlayer')}, signature='sv')
        if iface == PLAYER_IFACE:
            return dbus.Dictionary(
                {
                    'PlaybackStatus': dbus.String(self.status),
                    'Metadata': self._metadata(),
                    'Position': self.position,
                    'CanControl': dbus.Boolean(True),
                    'CanPlay': dbus.Boolean(True),
                    'CanPause': dbus.Boolean(True),
                    'CanGoNext': dbus.Boolean(True),
                    'CanGoPrevious': dbus.Boolean(True),
                },
                signature='sv',
            )
        return dbus.Dictionary({}, signature='sv')

    @dbus.service.method(PLAYER_IFACE)
    def PlayPause(self):
        self.status = 'Paused' if self.status == 'Playing' else 'Playing'
        record(f'PlayPause:{self.status}')

    @dbus.service.method(PLAYER_IFACE)
    def Next(self):
        self.index = (self.index + 1) % len(self.tracks)
        record(f'Next:{self.tracks[self.index][0]}')

    @dbus.service.method(PLAYER_IFACE)
    def Previous(self):
        self.index = (self.index - 1) % len(self.tracks)
        record(f'Previous:{self.tracks[self.index][0]}')


def main():
    verify_private_session()
    dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    _name = dbus.service.BusName(BUS_NAME, bus=bus)
    _player = SynthPlayer(bus)
    record('ready')
    loop = GLib.MainLoop()
    signal.signal(signal.SIGTERM, lambda *_: loop.quit())
    signal.signal(signal.SIGINT, lambda *_: loop.quit())
    loop.run()


if __name__ == '__main__':
    main()
