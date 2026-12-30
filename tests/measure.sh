#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ZURA_WALLPAPER:?select an absolute path to the wallpaper}"
python3 tests/test_measure.py
bash tests/nested.sh bench
