"""Exercise settings and simulated session controls inside the private compositor."""
import json
import os
import select
import signal
import socket
import stat
import subprocess
import time
import tomllib

from measure import mixed_soak, record
from overlays_scenario import OUT, RUNTIME, capture, ctl, has_surface_pixels, status, type_keys, until


PREFS = RUNTIME / 'config/zura-rice-rs/preferences.toml'
BLUE = RUNTIME / 'home/Pictures/Wallpapers/Blue.png'
PID = int(os.environ['ZURA_PID'])
CLOSED = 'settings=false page=none confirm=none'
PANEL_COLOR = bytes.fromhex('0a0a0a')
BLUE_COLOR = bytes.fromhex('184574')
ERROR_COLOR = bytes.fromhex('ff6b6b')
PANEL = '601,690 200x52'
SURFACES = {
    'settings': ('settings=true page=wallpaper confirm=none', PANEL),
    'session': ('settings=true page=session confirm=none', PANEL),
    'sidebar-left': ('left=true', '20,20 160x84'),
    'sidebar-right': ('right=true', '1520,20 160x84'),
    'launcher': ('search=true mode=Apps', '690,120 180x80'),
    'emoji': ('search=true mode=Emoji', '690,120 180x80'),
}


def frame(geometry):
    return subprocess.check_output(['grim', '-g', geometry, '-t', 'ppm', '-'])


def keys(*names):
    type_keys(*(arg for name in names for arg in ('-k', name)))


def visible(command):
    expected, region = SURFACES[command]
    state = status()
    open_count = sum(f'{name}=true' in state for name in ('settings', 'search', 'left', 'right'))
    return (expected in state and open_count == 1 and 'popup=false' in state
            and has_surface_pixels(region, PANEL_COLOR, 500))


def wait_for_choices():
    # Both the three- and four-row layouts extend here once the scan finishes.
    until(lambda: has_surface_pixels('1120,622 160x7', bytes.fromhex('121212'), 800),
          'first local wallpaper listed')


def select_first_image():
    from sidebars_scenario import click_at, sway
    # The first local file overlaps y=601 in both fixture layouts. Wait for
    # pointer focus, not just a mapped window immediately after Mod4+Escape.
    click_at(1170, 601, hover_ready=lambda: has_surface_pixels(
        '1130,599 110x5', bytes.fromhex('222222'), 420))
    until(lambda: has_surface_pixels('1130,599 110x5', bytes.fromhex('ebebeb'), 420),
          'clicked wallpaper row selected')
    sway('seat seat0 cursor set 640 420')


def show(command):
    region = SURFACES[command][1]
    before = frame(region)
    assert ctl(command) == 'ok'
    until(lambda: visible(command) and frame(region) != before, f'{command} visible and exclusive')


def change_page(page, *names, confirm='none'):
    body = '615,390 670x330'
    before = frame(body)
    keys(*names)
    expected = f'settings=true page={page} confirm={confirm}'
    until(lambda: expected in status() and frame(body) != before, f'render {expected}')


def desktop(color=BLUE_COLOR):
    return CLOSED in status() and has_surface_pixels(PANEL, color, 10000)


def check_preferences(audio=False):
    assert stat.S_IMODE(PREFS.stat().st_mode) == 0o600
    prefs = tomllib.loads(PREFS.read_text())
    assert prefs['wallpaper'] == str(BLUE), prefs
    assert prefs.get('show_audio_toggle', False) is audio, prefs


def reload_and_wait(color):
    log = OUT / 'shell.log'
    start = log.stat().st_size
    if PID <= 1 or os.getpgid(PID) != os.getpgrp():
        raise RuntimeError('shell outside private process group')
    os.kill(PID, signal.SIGHUP)
    until(lambda: b'settings: reloaded' in log.read_bytes()[start:] and desktop(color),
          'reload painted the saved wallpaper')


def check_wallpaper():
    assert CLOSED in status() and not PREFS.exists()
    type_keys('-M', 'logo', '-k', 'Escape', '-m', 'logo')
    until(lambda: visible('settings'), 'Super+Escape opened settings from desktop')
    wait_for_choices()
    capture('settings-original')
    select_first_image()
    until(lambda: has_surface_pixels('660,470 100x60', BLUE_COLOR, 5500), 'blue preview')
    capture('settings-wallpaper')
    assert not PREFS.exists()
    keys('Return')
    until(desktop, 'blue wallpaper on desktop after Apply')
    check_preferences()

    show('settings')
    wait_for_choices()
    select_first_image()
    keys('Return')
    until(lambda: visible('settings') and has_surface_pixels('615,740 665x45', ERROR_COLOR, 5),
          'corrupt wallpaper rejected')
    keys('Escape')
    until(desktop, 'corrupt wallpaper left desktop unchanged')
    check_preferences()

    show('settings')
    change_page('sidebar', 'Tab')
    capture('settings-sidebar')
    keys('Return')
    until(desktop, 'audio toggle saved and settings closed')
    check_preferences(audio=True)

    # Changing the private fixture distinguishes reloading from a stale desktop frame.
    original = BLUE.read_bytes()
    try:
        BLUE.write_bytes(subprocess.check_output(['magick', '-size', '384x216', 'xc:#246840', 'PNG24:-']))
        reload_and_wait(bytes.fromhex('246840'))
    finally:
        BLUE.write_bytes(original)
    reload_and_wait(BLUE_COLOR)
    check_preferences(audio=True)


def expect_silence(probe):
    if select.select([probe], [], [], .2)[0]:
        raise AssertionError(f'unexpected simulated request: {probe.recv(256)!r}')


def check_requests(probe):
    show('settings')
    change_page('sidebar', 'Tab')
    change_page('session', 'Tab')
    capture('settings-session')
    change_page('session', 'Return', confirm='lock')
    capture('settings-confirm')
    change_page('session', 'Escape')
    change_page('session', 'Return', confirm='lock')
    change_page('session', 'Return')
    expect_silence(probe)

    for index, action in enumerate(('lock', 'logout', 'suspend', 'reboot', 'shutdown')):
        if index:
            show('session')
        change_page('session', *(['Down'] * index), 'Return', confirm=action)
        expect_silence(probe)
        keys('Right', 'Return')
        until(desktop, f'{action} confirmed and settings closed')
        assert probe.recv(256) == action.encode('ascii')
        expect_silence(probe)


def check_pointer_controls(probe):
    from sidebars_scenario import click_at
    show('sidebar-right')
    click_at(1690, 49)
    until(lambda: visible('settings'), 'right sidebar settings button')
    click_at(1265, 337)
    until(desktop, 'settings close button')
    show('sidebar-right')
    click_at(1754, 49)
    until(lambda: visible('session'), 'right sidebar session button')
    click_at(680, 584)
    until(lambda: 'confirm=suspend' in status(), 'pointer selects suspend')
    expect_silence(probe)
    click_at(745, 596)
    until(desktop, 'simulated suspend confirmed by pointer')
    assert probe.recv(256) == b'suspend'
    expect_silence(probe)


def check_exclusion_and_capture(probe):
    for command in ('sidebar-left', 'settings', 'launcher', 'settings', 'sidebar-right', 'session'):
        show(command)
    change_page('session', 'Return', confirm='lock')
    log = RUNTIME / 'capture-log'
    assert ctl('snip') == 'ok'
    until(lambda: log.exists() and 'snip:' in log.read_text()
          and 'capture=false' in status() and desktop(), 'capture cancelled confirmation')
    expect_silence(probe)
    show('settings')
    assert ctl('color-picker') == 'ok'
    until(lambda: 'picker:' in log.read_text() and 'capture=false' in status() and desktop(),
          'color picker closed settings')
    show('settings')
    assert ctl('settings') == 'ok'
    until(desktop, 'settings toggled off')


def run_settings():
    from session_checks import check_services
    check_services()
    config = PREFS.with_name('config.toml')
    original = config.read_bytes()
    check_wallpaper()
    assert config.read_bytes() == original, 'settings overwrote hand-written config'
    show('session')
    change_page('session', 'Return', confirm='lock')
    change_page('session', 'Right', 'Return')
    until(lambda: has_surface_pixels('615,740 665x45', ERROR_COLOR, 5),
          'missing simulation receiver reported')
    keys('Escape')
    until(desktop, 'dismissed missing receiver error')
    endpoint = RUNTIME / 'zura-session-probe.sock'
    with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as probe:
        probe.bind(str(endpoint))
        endpoint.chmod(0o600)
        probe.settimeout(2)
        try:
            check_requests(probe)
            check_exclusion_and_capture(probe)
            check_pointer_controls(probe)
        finally:
            endpoint.unlink(missing_ok=True)
    print('Private shortcut, settings, reload, simulated requests and capture passed.')


def mixed_cycle(cycle, background):
    show('sidebar-left')
    show('settings')
    wait_for_choices()
    select_first_image()
    until(lambda: has_surface_pixels('660,470 100x60', BLUE_COLOR, 5500), 'mixed preview')
    change_page('sidebar', 'Tab')
    if cycle in (0, 24):
        keys('Return')
        until(lambda: CLOSED in status() and PREFS.exists() and
              tomllib.loads(PREFS.read_text())['show_audio_toggle'] == (cycle == 0),
              'sidebar preference committed')
        show('session')
    else:
        change_page('session', 'Tab')
    change_page('session', 'Return', confirm='lock')
    for command in ('launcher', 'sidebar-right', 'emoji'):
        show(command)
    assert ctl('close') == 'ok'

    def restored():
        current = status()
        closed = (CLOSED, 'search=false', 'left=false', 'right=false', 'osd=false', 'popup=false')
        return all(part in current for part in closed) and frame(SURFACES['emoji'][1]) == background

    until(restored, 'desktop restored after mixed cycle')


def run_settings_bench(*, soak=False):
    output = OUT / ('mixed-soak.jsonl' if soak else 'settings-benchmark.jsonl')

    def report(phase, metrics):
        line = json.dumps({'phase': phase, **metrics})
        print(line, flush=True)
        with output.open('a', encoding='utf-8') as stream:
            print(line, file=stream)

    def idle():
        time.sleep(3)
        return record(PID, 60, 1)

    report('warmup', record(PID, 5, .25))
    background = frame(SURFACES['emoji'][1])
    results = []
    for metrics in mixed_soak(lambda i: mixed_cycle(i, background), idle, batches=4 if soak else 1):
        phase = ('idle-before' if not metrics['cycles']
                 else f'idle-after-{metrics["cycles"]}' if soak else 'idle-after-cycles')
        report(phase, metrics)
        results.append(metrics)
    if not all(row['pass'] for row in results):
        raise RuntimeError('Mixed-cycle memory/CPU budget exceeded')
    print('Mixed-cycle benchmark passed.')
