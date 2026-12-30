# zura-rice-rs

A lightweight, pitch-black OLED (`#000000`) Wayland desktop shell written in native Rust + Iced (`tiny-skia`) for Hyprland, built as a native successor to [zura-rice](https://github.com/zuraruldev/zura-rice). It cuts idle desktop shell memory from ~922 MiB (`end4-pC`) and ~308 to 376 MiB (`zura-rice`) down to **~22 to 41 MiB PSS** while keeping the daily essentials: wallpaper, NoirClock, hover-only vertical tray, unified Apps/Clipboard/Emoji search, native notifications, volume/brightness OSD, Left/Right sidebars, Settings, and overlay-safe screenshots and color picker.

**Isolated by default; opt-in `--login` mode available.** Without `--login`, the binary requires a disposable test session and simulates session actions over a local probe socket. Pass `--login` (or use [`scripts/zura-session.sh`](scripts/zura-session.sh)) to run on your real Hyprland login session with confirmed `loginctl`/`hyprctl`/`systemctl` actions and byte-for-byte Quickshell rollback.

## At a Glance

| Area | Upstream (`end4-pC`) | `zura-rice` (Quickshell) | `zura-rice-rs` (Rust + Iced) |
| --- | --- | --- | --- |
| **Idle shell memory (`Pss`)** | ~922 MiB (~48 min) | ~308 MiB (fresh) / ~376 MiB (45 min) | ~22 MiB (no wallpaper) / ~38 MiB (4K idle) / **~41 MiB** (100-cycle soak & 28 min live Hyprland) |
| **Idle CPU (1 core)** | Qt/QML runtime | Qt/QML runtime | **0.033%** (60 s idle window after 100 mixed cycles) |
| **Runtime stack** | Quickshell + Qt 6 / QML | Quickshell + Qt 6 / QML | Single **14 MiB** native binary (`libc`, `libm`, `libgcc_s`) |
| **Surface palette** | Ash-gray dynamic Material (`#131315` to `#353436`) | Static pitch-black OLED (`#000000`, `#0A0A0A`, `#121212`) | Static pitch-black OLED (`#000000`, `#0A0A0A`, `#121212`) |
| **Vertical tray trigger** | Left hover and `Super` press | Hover-only on left edge | Hover-only 2 px left edge (`zura-edge`, never triggered by `Super`) |
| **Screen Snip & Color Picker** | Spawns `qs -p` IPC / sidebar-scoped timer | In-process `GlobalStates` timers | Waits for all overlays to close, then runs `slurp`/`grim`/`hyprpicker` via direct `argv` |
| **Desktop widgets** | 15 widgets mounted | `NoirClock` only | `NoirClock` only (wakes once per minute) |
| **Wallpaper switching** | Persistent grid + `ColorQuantizer` | `kdialog` picker | Built-in `384x216` preview picker + `Solid black` (`preferences.toml`) |
| **Sidebars & Search** | AI chat, Weeb/Booru, Translator, Football, Dock, Weather | Trimmed media + quick controls | Native `zbus` MPRIS2 Left Sidebar, Right Sidebar (7+2 toggles, sliders, notifications, calendar), unified Apps/Clipboard/Emoji overlay |
| **Auth, Lock & Rollback** | Shell-integrated hooks | Shell-integrated hooks | Independent `polkit-kde`, `hypridle`/`hyprlock`, confirmed `--login` actions, SHA-256 verified rollback |

## Benchmarks

Measured on Arch Linux (`x86_64`, `i5-1135G7`, 7.45 GiB RAM, 1920x1080, software `tiny-skia` renderer).

### 100-Cycle Mixed-Use Soak (`bash tests/nested.sh mixed-soak`, merged 4K wallpaper)

Each cycle opens and exercises the Left Sidebar, Settings + wallpaper preview, Sidebar toggle, Session confirmation, App Launcher, Right Sidebar, and Emoji picker, followed by a 60-second idle sampling window:

| Cycles | Before allocator/preview fix (Median PSS) | Current (`zura-rice-rs`, Median / Max PSS) | Idle CPU (1 core) |
| ---: | ---: | ---: | ---: |
| 0 (idle before) | 38.17 MiB | **38.18 MiB** | 0.017% |
| 25 mixed cycles | 90.10 MiB | **40.52 MiB** | 0.033% |
| 50 mixed cycles | 131.68 MiB | **41.16 MiB** | 0.033% |
| 75 mixed cycles | 164.91 MiB | **41.28 MiB** | 0.017% |
| 100 mixed cycles | 206.20 MiB | **41.43 MiB** | 0.033% |

- Total drift from cycle 25 to cycle 100: **+0.91 MiB** (`0.012 MiB/cycle`), kept flat via `384x216` preview decoding, exact-size `fit_cover` fast path, and single-threaded startup `mallopt` tuning (`M_ARENA_MAX = 2`, `M_MMAP_THRESHOLD = 128 KiB`).
- **Live Hyprland 0.57.2 desktop sample (`zura-rice-rs --login` with 4K wallpaper after 28 min uptime):** **41.3 MiB PSS** (`42,271 KiB`), `55.1 MiB RSS`, `0.2%` average CPU.
- **Idle without wallpaper (isolated scenarios):** **~22.2 to 22.5 MiB PSS** (`~33.0 to 33.4 MiB RSS`).
- **Disk / SSD writes:** Zero periodic writes during desktop use. Runtime socket and `flock` lock live on `/run/user/$UID` (`tmpfs`); `~/.config/zura-rice-rs/preferences.toml` is written atomically only when you save a Settings change.

*Note on fairness: Quickshell readings (`end4-pC` and `zura-rice`) were measured on a live Hyprland session running Qt/QML shell services, while the 100-cycle soak excludes the compositor and external login helpers (`hypridle`, `polkit-kde`, `wl-paste`/`cliphist`).*

## Features Included

- **Pitch-black OLED desktop & `NoirClock`:** Pure `#000000` canvas, `fit_cover` local PNG/JPEG wallpaper loader (8192x8192 / 128 MiB decode caps, solid black fallback), and hairline `NoirClock` anchored at `(312, 504)`.
- **Hover-only 2 px left system tray:** Implements `org.kde.StatusNotifierWatcher` and DBusMenu popups (nested submenus, checkmarks, disabled items, `Quit`), never opens on `Super`, and stays stable across Hyprland's `xdg_popup.grab` focus transfer.
- **Unified Search Overlay (`Tab` cycles `Apps -> Clipboard -> Emoji`):** Fuzzy `.desktop` app launcher (direct `argv`, no shell), `cliphist` clipboard history with `Shift + Delete` and RAM wipe on close, and searchable emoji picker.
- **Native Notifications & OSD:** Owns `org.freedesktop.Notifications` with top-right toasts, urgency accents, action buttons, DND, and history, plus top-center Volume (`0-150%` + mute) and Brightness (`0-100%`) OSD pills.
- **Left & Right Sidebars:** Left Sidebar (`Super + A`) with Home overview and native `zbus` MPRIS2 media controls; Right Sidebar (`Super + N`) with 7 default quick toggles (Wi-Fi, Bluetooth, Caffeine idle inhibitor, Mic mute, Night Light, Screen snip, Color picker), 2 optional toggles (Audio output, Game mode), Brightness/Volume sliders, Notification Center, and 6x7 Calendar.
- **Settings & Confirmed Session Controls (`Super + Esc` / `Ctrl + Alt + Delete`):** Live `384x216` wallpaper picker, optional Right Sidebar toggles saved atomically to `preferences.toml`, and two-step confirmed Lock / Log out / Suspend / Restart / Shut down (`Cancel` default) with absolute system command defaults and optional `config.toml` overrides.
- **Security & Isolation:** Strict isolated default mode, process-lifetime `flock` single-instance lock, `0600` peer-UID-verified IPC socket with no exec/confirm verbs, direct `argv` execution (no `sh -c`), zero network listeners, and Polkit/lock kept outside the shell.

## Install, Switch & Rollback (Hyprland)

Build and manage your Hyprland login setup without touching `~/.config/quickshell/`, `hypridle.conf`, or `hyprlock.conf` (see [docs/session-rehearsal.md](docs/session-rehearsal.md) for the full checklist):

```sh
cargo build --locked --release --bins --examples -j 3

# 1. Stage ~/.local/bin/zura-rice-rs, ~/.config/zura-rice-rs/config.toml (if absent),
#    and ~/.config/hypr/hyprland-zura-rs.lua without changing active hyprland.lua
bash scripts/zura-session.sh install --wallpaper "$HOME/Pictures/Wallpapers/your-wallpaper.png"

# 2. Verify config with Hyprland --verify-config, back up hyprland.lua with SHA-256, and switch
bash scripts/zura-session.sh switch
bash scripts/zura-session.sh status
# Log out and log back in to start zura-rice-rs --login.

# 3. Restore your exact original Quickshell hyprland.lua byte-for-byte at any time
bash scripts/zura-session.sh rollback

# 4. Remove only Rust-owned staged files (rolls back first if active; keeps config unless --purge)
bash scripts/zura-session.sh uninstall
```

## Keybindings & IPC

Managed by `~/.config/hypr/zura-rice-rs/keybinds.lua` (all other Hyprland window, workspace, app, media, zoom, and VM bindings remain intact):

| Shortcut | Action | IPC (`zura-rice-rs ctl --login ...`) |
| --- | --- | --- |
| `Super` (tap) | Toggle App Launcher (`Tab` cycles Apps / Clipboard / Emoji) | `launcher` |
| `Super + V` | Toggle Clipboard History (`Shift + Delete` deletes) | `clipboard` |
| `Super + .` | Toggle Emoji Picker | `emoji` |
| `Super + A` / `B` / `O` | Toggle Left Sidebar (Home & Media) | `sidebar-left` |
| `Super + N` | Toggle Right Sidebar (Quick Controls, Sliders, Notifications, Calendar) | `sidebar-right` |
| `Super + Esc` | Toggle Settings (Wallpaper / Sidebar / Session) | `settings` |
| `Ctrl + Alt + Delete` | Open Session Controls (Lock / Log out / Suspend / Restart / Shut down) | `session` |
| `Super + Shift + S` | Overlay-safe region screenshot (`slurp` + `grim` -> clipboard) | `snip` |
| `Super + Shift + C` | Overlay-safe color picker (`hyprpicker -a -n`) | `color-picker` |
| `Ctrl + Super + R` | Restart `zura-rice-rs --login` in place | (restarts process) |
| Volume / Brightness keys | Adjust audio/backlight + OSD | `volume-up`, `volume-down`, `volume-mute`, `brightness-up`, `brightness-down` |
| Left edge (2 px hover) | Reveal system tray (right-click for app menu & `Quit`) | `status`, `dnd`, `close`, `clear-notifications` |

Configuration uses `$XDG_CONFIG_HOME/zura-rice-rs/config.toml` (see [config.example.toml](config.example.toml)). Send `SIGHUP` (or click Reload in the Right Sidebar) to reload live; invalid edits keep the last working settings. UI changes save separately to `preferences.toml`.

## Try Without Changing Your Desktop

The test launcher runs a private 1920x1080 Sway or nested Hyprland 0.57.2 compositor with isolated D-Bus buses, private clipboard cache, and hardware stubs. No desktop window appears, and your live Hyprland/Quickshell setup stays untouched.

Dependencies: Rust 2024 with Cargo, Wayland, `libxkbcommon`, Fontconfig, Bash, D-Bus, Sway (headless backend), `jq`, `grim`, ImageMagick, `wtype`, `cliphist`, `wl-clipboard`, and Python 3 with `dbus-python` and `PyGObject`. Reference fonts: Space Grotesk Light and JetBrainsMono Nerd Font Medium. Coverage also uses `llvm-cov` and `llvm-profdata`.

```sh
cargo build --locked --release --bins --examples -j 3
# Optional on Arch if Sway is missing (stages test-only packages under target/)
bash tests/prepare-headless.sh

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

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
python3 -m unittest discover -s tests -p 'test_*.py'
bash -n scripts/zura-session.sh
bash tests/coverage.sh
bash tests/nested.sh mixed-soak
```

Current test suite: **61 Rust tests**, **17 Python harness/switch tests**, **8 Wayland/Hyprland E2E scenarios**, and **86.01% combined LLVM line coverage**.

The software renderer uses a [pinned two-line change to softbuffer](https://github.com/MalpenZibo/softbuffer/commit/8791db4844f58036bd25934f8133e11c31877933) for Wayland alpha, as used by [ashell](https://github.com/MalpenZibo/ashell). Keep `Cargo.lock` pinned for `iced_layershell 0.19.1` compatibility.

[Checkpoint 1 design](docs/superpowers/specs/2026-12-30-core-design.md) · [Checkpoint 1 results](docs/checkpoint-1.md) · [Checkpoint 2 design](docs/superpowers/specs/2026-12-30-daily-overlays-design.md) · [Checkpoint 2 results](docs/checkpoint-2.md) · [Checkpoint 3 design](docs/superpowers/specs/2026-12-30-sidebars-design.md) · [Checkpoint 3 results](docs/checkpoint-3.md) · [Checkpoint 4 results](docs/checkpoint-4.md) · [Checkpoint 5 results](docs/checkpoint-5.md) · [Checkpoint 6 design](docs/superpowers/specs/2026-12-30-login-mode-design.md) · [Checkpoint 6 results](docs/checkpoint-6.md)
