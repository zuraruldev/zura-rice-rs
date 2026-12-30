# zura-rice-rs

An experimental Rust + Iced shell for the pitch-black [zura-rice](https://github.com/zuraruldev/zura-rice) desktop. It renders the wallpaper, NoirClock and hover-only tray. Search apps, clipboard history or emoji, control media from the left sidebar, and open notifications, quick controls and the calendar on the right. Screenshots and the color picker wait for overlays to close.

**Isolated by default; opt-in `--login` mode available.** Without `--login`, the binary requires a disposable test session and simulates session actions via a local probe socket. Pass `--login` (or use [`scripts/zura-session.sh`](scripts/zura-session.sh)) to run against a real Hyprland Wayland login session with confirmed `loginctl`/`hyprctl`/`systemctl` session actions and byte-for-byte Quickshell rollback. Read the [session rehearsal and switch guide](docs/session-rehearsal.md) before switching.

## Try it without changing the desktop

The test launcher runs a private 1920 × 1080 Sway or nested Hyprland 0.57.2 compositor with separate D-Bus buses. It saves screenshots and exits. No desktop window appears, and your live Hyprland/Quickshell setup is untouched.

Use Rust 2024 with Cargo, Wayland, libxkbcommon, Fontconfig, Bash, D-Bus, Sway with a headless backend, jq, grim, ImageMagick, wtype, cliphist, wl-clipboard, and Python 3 with dbus-python and PyGObject. The reference fonts are Space Grotesk Light and JetBrainsMono Nerd Font Medium. The coverage check also uses llvm-cov and llvm-profdata matching rustc's LLVM major version.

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
bash tests/nested.sh overlays
bash tests/nested.sh sidebars
bash tests/nested.sh settings
bash tests/nested.sh hyprland
bash tests/nested.sh hyprland-login
```

Open the **Test output** directory printed by each run. `before.png` shows the desktop; `tray.png` and `popup.png` show the private test app; `overlays` captures `launcher.png`, `clipboard.png`, `emoji.png`, `osd-volume.png`, `osd-brightness.png`, and `notifications.png`; `sidebars` captures `sidebar-left-home.png`, `sidebar-left-media.png`, `sidebar-right.png`, and `sidebar-right-dnd.png`. `settings` captures the wallpaper picker, sidebar preferences and session confirmation. Screenshots can contain your wallpaper and paths in logs; the entire `target/` tree is ignored. The test app is deliberately not Discord.

Use `zura-rice-rs ctl <cmd>` inside an isolated session, or `zura-rice-rs ctl --login <cmd>` inside a `--login` session, to talk over `$XDG_RUNTIME_DIR/zura-rice-rs.sock` (`0600`, peer UID verified). Supported commands: `launcher`, `clipboard`, `emoji`, `sidebar-left`, `sidebar-right`, `settings`, `session`, `dnd`, `close`, `snip`, `color-picker`, `osd volume <0-150> [muted]`, `osd brightness <0-100>`, `volume-up`, `volume-down`, `volume-mute`, `brightness-up`, `brightness-down`, `dismiss-notification <id>`, `clear-notifications`, and `status`.

To stage, switch, or roll back on Hyprland without touching `~/.config/quickshell/`, see [`scripts/zura-session.sh`](scripts/zura-session.sh) and [docs/session-rehearsal.md](docs/session-rehearsal.md).

The desktop uses a separate XDG `zura-rice-rs/config.toml` inside the temporary session. See [config.example.toml](config.example.toml). SIGHUP reloads the settings; invalid input keeps the last working values. A missing image falls back to black. The two-pixel trigger is on the left edge. It does not reserve workspace or respond to Super. Search, sidebars, menus and Settings request keyboard focus only while open. Changes in Settings go into a separate private preferences file; the hand-written config stays unchanged.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
python3 -m unittest discover -s tests -p 'test_*.py'
bash -n scripts/zura-session.sh
bash tests/coverage.sh
# Sample startup PSS separately, then run the idle/soak trials.
bash tests/nested.sh startup
bash tests/nested.sh overlays-bench
bash tests/nested.sh sidebars-bench
bash tests/nested.sh settings-bench
bash tests/nested.sh mixed-soak
bash tests/measure.sh
```

The settings benchmark measures 60 seconds of idle time before and after 25 cycles through both sidebars, a wallpaper preview, session confirmation, launcher and emoji. It does not include login services.

The last command requires a real wallpaper path. Allow about 31 minutes. It records idle PSS and CPU, exercises 100 tray cycles, and writes JSON lines to the test output directory. The test compositor, input driver and simulated app are not counted. To stop a trial, interrupt its launcher. It cleans up its own temporary runtime and children. No changes to the live desktop need to be reversed.

The software renderer uses a [pinned two-line change to softbuffer](https://github.com/MalpenZibo/softbuffer/commit/8791db4844f58036bd25934f8133e11c31877933) for Wayland alpha, as used by [ashell](https://github.com/MalpenZibo/ashell). Keep the lockfile: newer keyboard prereleases are incompatible with iced_layershell 0.19.1. The tray uses system-tray for discovery and events, with targeted zbus calls for custom item paths, non-square icons and checking menu revisions before dispatch.

[Checkpoint 1 design](docs/superpowers/specs/2026-12-30-core-design.md) · [Checkpoint 1 results](docs/checkpoint-1.md) · [Checkpoint 2 design](docs/superpowers/specs/2026-12-30-daily-overlays-design.md) · [Checkpoint 2 results](docs/checkpoint-2.md) · [Checkpoint 3 design](docs/superpowers/specs/2026-12-30-sidebars-design.md) · [Checkpoint 3 results](docs/checkpoint-3.md) · [Checkpoint 4 results](docs/checkpoint-4.md) · [Checkpoint 5 results](docs/checkpoint-5.md) · [Checkpoint 6 design](docs/superpowers/specs/2026-12-30-login-mode-design.md) · [Checkpoint 6 results](docs/checkpoint-6.md)
