#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
cov=$(mktemp -d "$PWD/target/coverage.XXXXXXXX")
export LLVM_PROFILE_FILE="$cov/%p-%m.profraw"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
# Instrument workspace code alone. Dependency profiles dwarf the UI being measured.
cat > "$cov/runner" <<'RUNNER'
#!/bin/sh
exec "$@" -C instrument-coverage
RUNNER
chmod +x "$cov/runner"
export RUSTC_WORKSPACE_WRAPPER="$cov/runner"
cargo test --locked --tests --message-format=json --no-run > "$cov/units"
mapfile -t bins < <(jq -r 'select(.profile.test and .executable!=null) | .executable' "$cov/units")
for exe in "${bins[@]}"; do "$exe"; done
magick -size 384x216 xc:black -fill white -draw "rectangle 270,10 280,30" "$cov/wall.png"
export ZURA_WALLPAPER="$cov/wall.png"
cargo build --locked --bins
ZURA_BINARY="$PWD/target/debug/zura-rice-rs" bash tests/nested.sh tray
ZURA_BINARY="$PWD/target/debug/zura-rice-rs" bash tests/nested.sh edge
ZURA_BINARY="$PWD/target/debug/zura-rice-rs" bash tests/nested.sh reconnect
ZURA_BINARY="$PWD/target/debug/zura-rice-rs" bash tests/nested.sh overlays
ZURA_BINARY="$PWD/target/debug/zura-rice-rs" bash tests/nested.sh sidebars
ZURA_BINARY="$PWD/target/debug/zura-rice-rs" bash tests/nested.sh settings
ZURA_BINARY="$PWD/target/debug/zura-rice-rs" bash tests/nested.sh hyprland-login
objects=(-object "$PWD/target/debug/zura-rice-rs")
for exe in "${bins[@]}"; do objects+=( -object "$exe" ); done
llvm-profdata merge -sparse "$cov"/*.profraw -o "$cov/all.profdata"
llvm-cov report "${objects[@]}" -instr-profile="$cov/all.profdata" -ignore-filename-regex='(/tests/|/examples/|/.cargo/|/rustc/)' | tee "$cov/report"
awk '$1=="TOTAL" {ok=($10+0 >= 80)} END{exit !ok}' "$cov/report"
