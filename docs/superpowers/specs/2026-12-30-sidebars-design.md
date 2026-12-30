# zura-rice-rs · Checkpoint 3: Left & Right Sidebars Design

**Scope · 30 December 2026**

Extend the isolated Checkpoint 2 shell with on-demand pitch-black OLED Left and Right Sidebars while keeping idle PSS well under **150 MiB** and idle CPU under **1%**. Zero new external crates (`Cargo.lock` unchanged). Live Quickshell, host Wi-Fi/Bluetooth/audio/backlight/logind, user clipboard history, and autostart remain untouched.

## Architecture & Lifecycle

- **On-demand surfaces:** `sidebar_left_win` (`380 px` wide, anchored `Top | Bottom | Left`, 10 px margins, `Layer::Overlay`, `KeyboardInteractivity::Exclusive`, namespace `zura-sidebar-left`) and `sidebar_right_win` (`400 px` wide, anchored `Top | Bottom | Right`, 10 px margins, `Layer::Overlay`, `KeyboardInteractivity::Exclusive`, namespace `zura-sidebar-right`).
- **Mutual exclusivity & capture safety:** Opening one sidebar closes the other sidebar, search overlay, and tray popup. Triggering `snip` or `color-picker` (via IPC or from the Right Sidebar's own quick toggles) closes BOTH sidebars along with all other overlays and awaits compositor `Closed` acknowledgements before spawning the capture tool.
- **Zero idle polling:** Hardware snapshots (Wi-Fi, Bluetooth, mic, volume, brightness, night light, uptime, MPRIS players) are fetched ONLY when a sidebar opens or when the user interacts with a control inside an open sidebar. Closing a sidebar destroys its layer surface via `RemoveWindow` and drops transient snapshots.
- **Local IPC extensions (`zura-rice-rs ctl <cmd>`):**
  - `sidebar-left` — toggle Left Sidebar
  - `sidebar-right` — toggle Right Sidebar
  - `dnd` — toggle Do Not Disturb (suppresses notification popup toasts while still recording incoming notifications in the Right Sidebar's notification center)
  - `status` — appends `left=<bool> right=<bool> dnd=<bool>`

## Left Sidebar (Home & Media)

1. **Navigation:** Top tab switcher (`Home`, `Media`), `Tab` toggles page, `Escape` closes sidebar.
2. **Home Page:**
   - **Clock & Uptime card:** Local 24-hour time (`ClockFace`), formatted date (`Weekday, DD Month`), and live uptime read from `/proc/uptime` (`Up · Xh Ym`).
   - **Media summary card:** Displays the active MPRIS player's track title, artist, and playback status (or an honest empty state `Nothing playing`), clicking opens the Media page.
   - **System snapshot card:** Concise live readout (Network, Bluetooth, Volume, Brightness, DND, Unread notifications) with a button to open the Right Sidebar.
3. **Media Page (Native `zbus` MPRIS):**
   - Discovers `org.mpris.MediaPlayer2.*` peers directly over the session D-Bus (`zbus` 5, zero `playerctl` subprocess dependency).
   - Displays player identity, track title, artist, album, playback status (`Playing` / `Paused` / `Stopped`), progress bar when duration > 0, player selector pills when multiple players are active, and working `Previous`, `Play / Pause`, and `Next` controls.
   - Bounds player count (max 8) and metadata string lengths (title/artist/album ≤ 128 chars).

## Right Sidebar (Header · Quick Toggles · Sliders · Notifications · Calendar)

Matches the pitch-black OLED visual hierarchy of the reference sidebar (`#000000` / `#0A0A0A` surfaces, `#333333` outlines, `#EBEBEB` active pills with `#000000` ink, `#F5F5F5` / `#B3B3B3` / `#8A8A8A` text — all WCAG AA verified):

1. **Header bar:** `user@host`, live uptime (`Up · Xh Ym`), Reload config button, and Close button (no unbuilt/dead placeholder buttons).
2. **Quick Toggles:**
   - Default live seven:
     1. **Internet** (`nmcli` Wi-Fi radio state + active SSID / `Disconnected`)
     2. **Bluetooth** (`bluetoothctl show` powered state + connected count / `Off`)
     3. **Caffeine** (idle inhibitor holding a child `systemd-inhibit --what=idle --who=zura-rice-rs --why=Caffeine --mode=block sleep infinity` or optional config `inhibit_command` with `kill_on_drop(true)` and clean termination on toggle-off / exit)
     4. **Mic** (`wpctl get-volume @DEFAULT_AUDIO_SOURCE@` / `set-mute toggle`)
     5. **Night Light** (`pgrep -x hyprsunset` / start detached `hyprsunset -t 4000` or stop)
     6. **Color Picker** (triggers `color-picker` close-before-capture flow)
     7. **Screen Snip** (triggers `snip` close-before-capture flow)
   - Optional config flags (off by default, matching approved architecture): `show_audio_toggle = false` (`wpctl` sink mute) and `show_game_mode_toggle = false` (`hyprctl` animations/blur toggle).
3. **Quick Sliders:**
   - **Brightness** (`0..=100%`, `brightnessctl -m` read + `set <pct>%` on slider release)
   - **Volume** (`0..=150%`, mute toggle button + `wpctl` read + `set-volume` on slider release)
4. **Notification Center:**
   - Renders stored notifications from `NotificationStore::history()` (newest first, up to 64 bounded items, with per-item dismiss button, **Do Not Disturb** toggle button, count label, **Clear all** button, and explicit empty state `No notifications`).
   - While **DND** is enabled, incoming D-Bus notifications still get valid IDs and appear in the Right Sidebar's notification center, while floating popup toasts are suppressed.
5. **Calendar Widget:**
   - Monday-first 6×7 month calendar grid (`Mo Tu We Th Fr Sa Su`) with previous/next month arrows, month+year header, `Today` jump button when viewing another month, and crisp `#EBEBEB` highlight on today's date.

## Verification & Budget

- Pure Rust unit tests cover calendar math (leap years, year boundaries, Monday-first grid), MPRIS metadata parsing & bounds, hardware parser functions (`nmcli`, `bluetoothctl`, `wpctl` source/sink, `/proc/uptime`), DND & notification center history persistence/dismissal, IPC command parsing, and sidebar mutual-exclusivity / close-before-capture state transitions.
- Isolated headless Sway + private D-Bus `sidebars` scenario spawns a synthetic `org.mpris.MediaPlayer2.zuratest` D-Bus fixture and private stub tools on `PATH` (never touching host Wi-Fi, Bluetooth, audio, backlight, or logind), verifies Left & Right sidebars visually with screenshots, exercises MPRIS `PlayPause`/`Next`, DND + Notification Center, Calendar month navigation, Quick Toggles, Caffeine inhibitor cleanup, and Right Sidebar Snip closing the sidebar before capture.
- Targets: `cargo fmt --check`, `cargo clippy --locked --offline --all-targets -- -D warnings`, ≥80% LLVM line coverage, idle PSS **< 150 MiB** and idle CPU **< 1%** after 25 full sidebar open/close cycles (`sidebars-bench`).
