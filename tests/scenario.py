"""Exercise only the private compositor, with frame-based assertions."""
import os
from contextlib import contextmanager
from pathlib import Path
import subprocess
import sys
import time

OUT = Path(os.environ['ZURA_OUT'])
IPC = Path(os.environ['ZURA_IPC'])
RUNTIME = Path(os.environ['XDG_RUNTIME_DIR'])
EVENTS = OUT / 'events'


def ctl(command):
    subprocess.run(['swaymsg', '-s', str(IPC), '-q', command], check=True)


def move(x, y):
    ctl(f'seat seat0 cursor set {x} {y}')


def click(button):
    ctl(f'seat seat0 cursor press button{button}')
    ctl(f'seat seat0 cursor release button{button}')


def capture(name):
    path = OUT / (name + '.png')
    subprocess.run(['grim', str(path)], check=True)
    return path


def events():
    return EVENTS.read_text().splitlines() if EVENTS.exists() else []


def until(test, label, limit=15):
    deadline = time.monotonic() + limit
    while time.monotonic() < deadline:
        if test():
            return
        time.sleep(.025)
    raise AssertionError(f'{label}: {events()}')


def shown():
    frame = subprocess.check_output(['grim', '-g', '16,1048 14x10', '-t', 'ppm', '-'])
    return b'\x00\xdc\xb4' in frame


def menu_visible():
    frame = subprocess.check_output(['grim', '-g', '65,912 60x6', '-t', 'ppm', '-'])
    return b'\x10\x10\x10' * 24 in frame


def assert_hidden(reason):
    for _ in range(5):
        if shown():
            raise AssertionError(reason)


def cycle():
    move(1, 1054)
    until(shown, 'reveal')
    move(640, 420)
    until(lambda: not shown(), 'hide')


def wait_for_edge_buffer(height, start):
    def committed():
        trace = (OUT / 'shell.log').read_text()[start:]
        return '.commit()' in trace.partition(f'set_destination(2, {height})')[2]
    until(committed, f'edge buffer committed at {height}', 15)


def edge_cases():
    subprocess.run(['wtype', '-M', 'logo', '-M', 'shift', '-k', 's', '-m', 'shift', '-m', 'logo'], check=True)
    assert_hidden('screenshot shortcut exposed the tray')
    move(1, 1054)
    until(shown, 'hover before outside click')
    move(24, 1054)
    click(3)
    until(lambda: 'open 0' in events(), 'menu before outside click')
    until(menu_visible, "disabled item frame")
    move(120, 928)
    capture('disabled')
    click(1)
    assert not any(v.startswith('clicked') for v in events())
    move(620, 420)
    click(1)
    until(lambda: not shown(), 'outside dismissal')
    move(2, 1054)
    assert_hidden('outside dismissal retained pointer area')
    move(1, 1054)
    until(shown, 'hover before leave')
    move(24, 1054)
    click(3)
    until(menu_visible, 'popup before leave')
    move(120, 965)
    capture('crossed')
    start = (OUT / 'shell.log').stat().st_size
    move(710, 402)
    until(lambda: not shown(), 'leaving tray and menu')
    wait_for_edge_buffer(1080, start)
    start = (OUT / 'shell.log').stat().st_size
    ctl('output * mode 1280x720')
    until(lambda: b'1280 720' in subprocess.check_output(['grim', '-t', 'ppm', '-'])[:32], 'output shrink')
    wait_for_edge_buffer(720, start)
    move(2, 695)
    capture('shrink')
    move(1, 695)
    until(lambda: b'\x00\xdc\xb4' in subprocess.check_output(['grim', '-g', '16,688 14x10', '-t', 'ppm', '-']), 'resized reveal')
    start = (OUT / 'shell.log').stat().st_size
    move(600, 400)
    until(lambda: b'\x00\xdc\xb4' not in subprocess.check_output(['grim', '-g', '16,688 14x10', '-t', 'ppm', '-']), 'hide before restoring output')
    wait_for_edge_buffer(720, start)
    start = (OUT / 'shell.log').stat().st_size
    ctl('output * mode 1920x1080')
    until(lambda: b'1920 1080' in subprocess.check_output(['grim', '-t', 'ppm', '-'])[:32], 'output restore')
    move(300, 400)
    wait_for_edge_buffer(1080, start)
    cycle()
    print('Edge, outside dismissal, resize and shortcut passed.')


def reconnect():
    move(1, 1054)
    assert_hidden('empty tray')
    move(640, 420)
    with child_process([sys.executable, 'tests/fixture.py']):
        until(lambda: 'layout' in events(), 'first app menu read')
        assert_hidden('first app before hover')
        move(1, 1054)
        until(shown, 'first app appears')
        move(24, 1054)
        click(3)
        until(menu_visible, 'popup before removal')
    until(lambda: not shown() and not menu_visible(), 'app removed while popup open')
    move(640, 420)
    layouts = events().count('layout')
    with child_process([sys.executable, 'tests/fixture.py']):
        until(lambda: events().count('layout') > layouts, 'replacement app menu read')
        assert_hidden('replacement app before hover')
        cycle()
    print('Empty tray, removal and replacement registration passed.')


def exercise(peer):
    until(lambda: 'registered' in events(), 'registration')
    if sys.argv[1] == 'bench':
        from measure import benchmark
        benchmark(cycle)
        return
    if sys.argv[1] == 'edge':
        edge_cases()
        return
    move(2, 1054)
    assert_hidden('x=2 should not reveal the bar')
    move(1, 1054)
    until(shown, 'hover')
    move(24, 1054)
    capture('tray')
    click(1)
    until(lambda: 'primary' in events(), 'primary activation')
    click(3)
    until(lambda: 'open 0' in events(), 'right click')
    until(menu_visible, "first popup frame")
    move(130, 964)
    capture('popup')
    click(1)
    until(lambda: 'open 2' in events(), 'submenu')
    capture('submenu')
    subprocess.run(['wtype', '-s', '1500', '-k', 'Escape'], check=True)
    until(lambda: not shown(), 'Escape dismissal')
    move(700, 500)
    until(lambda: 'set_destination(2, 1080)' in (OUT / 'shell.log').read_text().rsplit('set_size(48, 0)', 1)[-1], 'edge committed after Escape', 12)
    assert_hidden('stable Escape dismissal')
    move(1, 1054)
    until(shown, 'second reveal')
    move(24, 1054)
    click(3)
    until(lambda: events().count('open 0') == 2, 're-open')
    until(menu_visible, "updated popup frame")
    move(130, 1004)
    capture('updated')
    click(1)
    peer.wait(timeout=4)
    assert [e for e in events() if e.startswith('clicked')] == ['clicked 42'], events()
    print('Quit delivered once to the updated ID; fixture exited.')


@contextmanager
def child_process(args, **kwargs):
    proc = subprocess.Popen(args, **kwargs)
    try:
        yield proc
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=3)
        if proc.stdin:
            proc.stdin.close()
        if proc.stdout:
            proc.stdout.close()


def main():
    if not (RUNTIME.name.startswith('zura-test.') and IPC.parent == RUNTIME
            and Path(os.environ['WAYLAND_DISPLAY']).parent == RUNTIME
            and os.environ['DBUS_SESSION_BUS_ADDRESS'] == f'unix:path={RUNTIME}/bus'):
        raise RuntimeError('private compositor and bus required')
    with child_process(['target/release/examples/test_seat'], stdin=subprocess.PIPE,
                       stdout=subprocess.PIPE) as seat:
        if seat.stdout.readline().strip() != b'ready':
            raise RuntimeError('isolated virtual pointer failed to start')
        move(640, 420)
        capture('before')
        if sys.argv[1] == 'reconnect':
            reconnect()
            return
        if sys.argv[1] == 'overlays':
            from overlays_scenario import run_overlays
            run_overlays()
            return
        if sys.argv[1] == 'overlays-bench':
            from overlays_scenario import run_overlays_bench
            run_overlays_bench()
            return
        if sys.argv[1] in ('settings', 'settings-bench', 'mixed-soak'):
            from settings_scenario import run_settings, run_settings_bench
            if sys.argv[1] == 'settings':
                run_settings()
            else:
                run_settings_bench(soak=sys.argv[1] == 'mixed-soak')
            return
        if sys.argv[1] == 'sidebars':
            from sidebars_scenario import run_sidebars
            run_sidebars()
            return
        if sys.argv[1] == 'sidebars-bench':
            from sidebars_scenario import run_sidebars_bench
            run_sidebars_bench()
            return
        with child_process([sys.executable, 'tests/fixture.py']) as peer:
            exercise(peer)


if __name__ == '__main__':
    main()
