"""Own a private compositor process group and clean up even on interruption."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time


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
    if mode in ('overlays', 'overlays-bench'):
        probe = str(root / 'tests/capture_probe.py')
        lines.append('snip_command = ' + json.dumps(['/usr/bin/python3', probe, 'snip']))
        lines.append('color_picker_command = ' + json.dumps(['/usr/bin/python3', probe, 'picker']))
    if lines:
        config_dir = runtime / 'config/zura-rice-rs'
        config_dir.mkdir(mode=0o700)
        (config_dir / 'config.toml').write_text('\n'.join(lines) + '\n', encoding='utf-8')
    return env


def interrupted(_signum, _frame):
    raise KeyboardInterrupt


def run(mode):
    if mode not in ('probe', 'startup', 'smoke', 'tray', 'edge', 'bench', 'reconnect', 'overlays', 'overlays-bench'):
        raise ValueError('unknown test scenario')
    root = Path(__file__).resolve().parents[1]
    (root / 'target').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='zura-test.', dir=os.environ['XDG_RUNTIME_DIR']) as tmp:
        env = private_env(root, Path(tmp), mode)
        signal.signal(signal.SIGTERM, interrupted)
        process = subprocess.Popen(['/usr/bin/bash', 'tests/nested.sh', '--private', mode],
                                   cwd=root, env=env, start_new_session=True)
        return wait_owned_group(process)


if __name__ == '__main__':
    sys.exit(run(sys.argv[1]))
