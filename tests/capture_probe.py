"""Synthetic capture probe that verifies all overlays closed before capture."""
import os
from pathlib import Path
import subprocess
import sys


def main():
    kind = sys.argv[1]
    binary = os.environ['ZURA_BINARY']
    runtime = Path(os.environ['XDG_RUNTIME_DIR'])
    status = subprocess.check_output([binary, 'ctl', 'status'], text=True).strip()
    for expected in ('search=false', 'osd=false', 'notifications=0',
                     'popup=false', 'left=false', 'right=false', 'settings=false',
                     'page=none', 'confirm=none'):
        if expected not in status:
            raise AssertionError(f'{kind} invoked while overlay still open: {status}')
    with (runtime / 'capture-log').open('a', encoding='utf-8') as stream:
        print(f'{kind}:{status}', file=stream)


if __name__ == '__main__':
    main()
