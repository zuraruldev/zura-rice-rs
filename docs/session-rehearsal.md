# Trying and Switching to the Rust Shell

By default (without `--login`), `zura-rice-rs` and `zura-rice-rs ctl` require a disposable test session and **cannot lock your screen, log you out, suspend, restart or shut down the machine.** Real login mode requires the explicit `--login` flag and uses reversible Hyprland configuration staging so you can return to Quickshell cleanly at any time.

## Option 1: Rehearse in an isolated session (zero changes to your desktop)

1. Use the dependencies in the [README](../README.md). From the repository root, build with `cargo build --locked --release --bins --examples -j 3`. This stages the binary under `target/release/` without installing anything.
2. Optionally point `ZURA_WALLPAPER` at an absolute path to a local PNG or JPEG. Run `bash tests/nested.sh settings`, `bash tests/nested.sh hyprland`, or `bash tests/nested.sh hyprland-login`. Each launcher creates a temporary home, private cliphist cache, private D-Bus buses, and an isolated compositor, then exits cleanly. Run `bash tests/nested.sh mixed-soak` for the 100-cycle memory/CPU soak check.
3. Open the directory shown as **Test output**. Keep it private: screenshots can include your wallpaper. Interrupting the launcher tears down the test processes and temporary home. No logout, service restart or Quickshell restore is necessary.

## Controls in Settings

| Control | Behavior |
| --- | --- |
| Super + Esc or `ctl [--login] settings` | Toggle Settings. Hyprland/Sway owns the shortcut so idle desktop surfaces never need keyboard focus. |
| Tab, Up / Down, Enter | Change page, select an item, apply it. You can also click the controls. |
| Wallpaper | Preview a picture or select solid black. Esc discards an uncommitted selection. The current image stays visible on a failed preview. |
| Sidebar | Toggle the extra audio output or game mode button. Reopen the right sidebar to see the change. |
| `ctl [--login] session` or Session in the right sidebar | Open the five session actions. Choose an action, then Right and Enter to confirm. Enter alone cancels the confirmation. Esc cancels first, then closes. |

The picker scans `Pictures/Wallpapers` without descending into subdirectories. It examines up to 4,096 entries, lists up to 256 regular PNG/JPEG files in sorted order, and includes the configured background so you can restore it. It decodes only the selected image.

The panel writes only changes to `wallpaper`, `show_audio_toggle` and `show_game_mode_toggle` in `$XDG_CONFIG_HOME/zura-rice-rs/preferences.toml`. These values override the corresponding fields in `config.toml`. The value `"black"` means no image. Writes replace a private file atomically and reject stale or invalid settings. SIGHUP rereads both files. Session command overrides (`lock_command`, `logout_command`, `suspend_command`, `reboot_command`, `shutdown_command`) live only in `config.toml`, are used only under `--login`, and cannot be altered via `preferences.toml` or IPC.

In isolated mode (default), confirmed Session actions write only a short wire name to `$XDG_RUNTIME_DIR/zura-session-probe.sock`. In `--login` mode, confirmed actions run `/usr/bin/loginctl lock-session`, `/usr/bin/hyprctl dispatch exit`, `/usr/bin/systemctl suspend`, `/usr/bin/systemctl reboot`, or `/usr/bin/systemctl poweroff` (or the validated `config.toml` overrides) with a 30-second timeout while keeping Polkit authentication and `hypridle`/`hyprlock` outside the shell.

## Option 2: Stage, switch, and roll back on Hyprland (opt-in)

[`scripts/zura-session.sh`](../scripts/zura-session.sh) manages only Rust-owned files and never modifies `~/.config/quickshell/`, `~/.config/hypr/hypridle.conf`, `~/.config/hypr/hyprlock.conf`, or your wallpapers:

```sh
# 1. Build the release binary
cargo build --locked --release --bins --examples -j 3

# 2. Stage ~/.local/bin/zura-rice-rs, ~/.config/zura-rice-rs/config.toml (if absent),
#    and ~/.config/hypr/hyprland-zura-rs.lua without changing active hyprland.lua
bash scripts/zura-session.sh install --wallpaper "$HOME/Pictures/Wallpapers/your-wallpaper.png"

# 3. Inspect status before switching
bash scripts/zura-session.sh status

# 4. Verify hyprland-zura-rs.lua with Hyprland --verify-config, back up hyprland.lua
#    verbatim with its SHA-256 checksum, and switch (does not kill your active session)
bash scripts/zura-session.sh switch
# Log out and log back in to start zura-rice-rs --login.

# 5. Roll back to Quickshell byte-for-byte at any time
bash scripts/zura-session.sh rollback
# Log out and log back in to return to Quickshell.

# 6. Optional: uninstall Rust-owned staged files (rolls back first if active;
#    keeps ~/.config/zura-rice-rs/ unless --purge is passed)
bash scripts/zura-session.sh uninstall
```

### Verification checklist after your first login switch

- Confirm `bash scripts/zura-session.sh status` shows `mode=zura-rice-rs` and `backup=verified`.
- Confirm `zura-rice-rs ctl --login status` includes `session=login` and a second `zura-rice-rs --login` exits with `already running`.
- Confirm Polkit prompts work via `/usr/lib/polkit-kde-authentication-agent-1` (allow, deny, and cancel).
- Confirm manual lock (`Super + L` or Session -> Lock), idle lock, and lock before suspend work via `hypridle` + `hyprlock`, and remain active if `zura-rice-rs` stops.
- Confirm `Super + Esc`, launcher, clipboard (`wl-paste --watch cliphist store`), emoji, left/right sidebars, `Super + Shift + S`, `Super + Shift + C`, volume, and brightness shortcuts work with focused apps.
- If anything fails on login, switch to a TTY and run `bash scripts/zura-session.sh rollback` to restore your exact original Quickshell `hyprland.lua`.
