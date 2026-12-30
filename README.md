# zura-rice-rs

A local Rust + Iced experiment for the pitch-black [zura-rice](https://github.com/zuraruldev/zura-rice) desktop. This first build draws the wallpaper, NoirClock and a hover-only system tray. It is **not a login shell replacement**. It has no lock screen, Polkit agent, notification service or launcher.

## Try it without changing the desktop

The test launcher runs a private 1920 × 1080 Sway compositor with a separate D-Bus session. It saves screenshots and exits. No desktop window appears. The binary rejects an ordinary login environment; do not add it to autostart.

Use Rust 2024 with Cargo, Wayland, libxkbcommon, Fontconfig, Bash, D-Bus, Sway with a headless backend, jq, grim, ImageMagick, wtype and Python 3 with dbus-python and PyGObject. The reference fonts are Space Grotesk Light and JetBrainsMono Nerd Font Medium. The coverage check also uses llvm-cov and llvm-profdata matching rustc's LLVM major version.

From the project directory:

```sh
cargo build --locked --release --bins --examples -j 3
# Optional on Arch if Sway is missing. Downloads test-only packages under target/,
# checks them against the local pacman database, and does not install them.
bash tests/prepare-headless.sh

# A black background is the fallback. Set this to a local PNG for the wallpaper.
export ZURA_WALLPAPER="$HOME/Pictures/wallpaper.png"
bash tests/nested.sh tray
bash tests/nested.sh edge
bash tests/nested.sh reconnect
```

Open the **Test output** directory printed by each run. `before.png` shows the desktop; `tray.png` and `popup.png` show the private test app. Screenshots can contain your wallpaper and paths in logs; the entire `target/` tree is ignored. The test app is deliberately not Discord.

The desktop uses a separate XDG `zura-rice-rs/config.toml` inside the temporary session. See [config.example.toml](config.example.toml). SIGHUP reloads the settings; invalid input keeps the last working values. A missing image falls back to black. The two-pixel trigger is on the left edge. It does not reserve workspace or respond to Super. Only an open menu requests keyboard focus.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
python3 tests/test_measure.py
python3 tests/test_launch.py
bash tests/coverage.sh
# Sample startup PSS separately, then run the idle/soak trial.
bash tests/nested.sh startup
bash tests/measure.sh
```

The last command requires a real wallpaper path. Allow about 31 minutes. It records idle PSS and CPU, exercises 100 tray cycles, and writes JSON lines to the test output directory. The test compositor, input driver and simulated app are not counted. To stop a trial, interrupt its launcher. It cleans up its own temporary runtime and children. No changes to the live desktop need to be reversed.

The software renderer uses a [pinned two-line change to softbuffer](https://github.com/MalpenZibo/softbuffer/commit/8791db4844f58036bd25934f8133e11c31877933) for Wayland alpha, as used by [ashell](https://github.com/MalpenZibo/ashell). Keep the lockfile: newer keyboard prereleases are incompatible with iced_layershell 0.19.1. The tray uses system-tray for discovery and events, with targeted zbus calls for custom item paths, non-square icons and checking menu revisions before dispatch.

[Approved design](docs/superpowers/specs/2026-12-30-core-design.md) · [Build plan](docs/superpowers/plans/2026-12-30-core.md) · [Trial results](docs/checkpoint-1.md)
