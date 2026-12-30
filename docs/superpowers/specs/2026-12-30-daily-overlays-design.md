# zura-rice-rs · Checkpoint 2: Daily Overlays Design

**Scope · 30 December 2026**

Extend the isolated Checkpoint 1 desktop core with everyday on-demand overlays while keeping idle memory well below the **150 MiB PSS** complete-shell target and preserving the pitch-black OLED (`#000000`) aesthetic. Nothing touches the live Quickshell session, user clipboard history, or login configuration.

## Components

1. **Local IPC (`zura-rice-rs ctl <cmd>`)**
   - Unix-domain socket inside the validated private runtime directory (`$XDG_RUNTIME_DIR/zura-rice-rs.sock`, mode `0600`), bounded line length (512 bytes), read timeout (2 s), bounded concurrency (8).
   - Commands: `launcher`, `clipboard`, `emoji`, `close`, `snip`, `color-picker`, `osd volume <0-150> [muted]`, `osd brightness <0-100>`, `volume-up`, `volume-down`, `volume-mute`, `brightness-up`, `brightness-down`, `dismiss-notification <id>`, `clear-notifications`, `status`.
   - `ctl` validates private runtime isolation before connecting and never targets host sockets.

2. **Unified Search Overlay (Launcher · Clipboard · Emoji)**
   - Single on-demand `Layer::Overlay` surface (`560 × 440` logical px, anchored top-center, `KeyboardInteractivity::Exclusive`), created only when opened and destroyed via `RemoveWindow` on close.
   - **Apps (`Super + Tab`):** Scans XDG `.desktop` directories on demand, ignores `NoDisplay`/`Hidden`, parses `Exec` field codes safely without a shell, ranks by case-insensitive fuzzy match, and launches detached.
   - **Clipboard (`Super + V`):** Uses `cliphist` as storage (`cliphist list`, `cliphist decode <id>` piped to `wl-copy`, `cliphist delete`). Loaded only while Clipboard mode is open, cleared and shrunk on close or mode switch. Clipboard entry contents are **never logged** to stdout, stderr, or error messages.
   - **Emoji (`Super + .`):** Built-in curated emoji catalog compiled into the binary (zero external dependency), plus optional `emoji_file` config path (`fuzzel-emoji.sh` `### DATA ###` or plain `<glyph> <keywords>` format, capped at 512 KiB). Selecting an emoji copies it via `wl-copy` and closes the overlay.
   - Keyboard navigation: `Up`/`Down` to select, `Enter` to activate, `Tab` to cycle modes, `Shift+Delete` in Clipboard mode to remove entry, `Escape` to dismiss.

3. **Notifications (`org.freedesktop.Notifications`)**
   - Native `zbus` server at `/org/freedesktop/Notifications` requesting `org.freedesktop.Notifications` with `DoNotQueue` (degrades gracefully if another daemon holds the name).
   - Implements `Notify`, `CloseNotification`, `GetCapabilities`, `GetServerInformation`, `NotificationClosed`, and `ActionInvoked`.
   - Bounds summary (160 chars), body (512 chars), actions (8), icon RGBA (`image-data` up to 256 × 256), visible popups (5), and history (64).
   - Renders on an on-demand top-right `Layer::Overlay` surface created only while popups are active and destroyed when the last popup closes or expires.

4. **Volume & Brightness OSD**
   - On-demand pill surface (`300 × 58` logical px, top-center, `Layer::Overlay`, `KeyboardInteractivity::None`, `events_transparent: true`) created when triggered and destroyed after 1.8 s of inactivity (generation-guarded timer).
   - Reads/adjusts audio via `wpctl` and backlight via `brightnessctl` with no shell invocation, plus direct IPC updates for deterministic testing.

5. **Screenshot & Color Picker Triggers**
   - `snip` (`Super + Shift + S`) and `color-picker` (`Super + Shift + C`) **close every open overlay** (tray popup, search overlay, OSD, notification popups) and wait a brief settle window before spawning `slurp` + `grim` -> `wl-copy` or `hyprpicker -a -n`.
   - Prevents overlapping capture invocations, validates `slurp` geometry before calling `grim`, and cancels cleanly on non-zero exit.

## Verification & Budget

- Unit and integration tests cover IPC parsing/auth, fuzzy search, `.desktop` Exec parsing, clipboard privacy/on-demand clearing, emoji loading, notification lifecycle/bounds/D-Bus signals, OSD parsing/timer epochs, and capture overlay ordering.
- Isolated headless Sway + private D-Bus + private `cliphist` database + private `XDG_DATA_HOME/applications` exercise every overlay end to end with screenshots and `notify-send` / `gdbus` delivery checks.
- Targets: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, ≥80% project line coverage, idle PSS well under **150 MiB** (returning near Checkpoint 1 baseline after closing overlays) and idle CPU **< 1%**.

[Checkpoint 2 implementation plan](../plans/2026-12-30-daily-overlays.md)
