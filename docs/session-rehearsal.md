# Trying the Rust shell without replacing Quickshell

The executable and its `ctl` client require a disposable session. Do not put either in your login configuration. The current session menu sends a test message only. **It cannot lock your screen, log you out, suspend, restart or shut down the machine.**

## Stage and remove a local build

1. Use the dependencies in the [README](../README.md). From the repository root, build with `cargo build --locked --release --bins --examples -j 3`. This stages the binary under `target/release/` without installing anything system-wide.
2. Optionally point `ZURA_WALLPAPER` at an absolute path to a local PNG or JPEG. Run `bash tests/nested.sh settings`. The launcher creates a temporary home, private cliphist cache, D-Bus session and virtual Sway display. The test drives the UI, takes screenshots, then exits. Run `bash tests/nested.sh settings-bench` for the mixed workload.
3. Open the directory shown as **Test output**. Keep it private: screenshots can include your wallpaper. To stop early, interrupt the launcher. It tears down the test processes and temporary home. Discard only that run's output directory when you no longer need the evidence. No logout, service restart or Quickshell restore is necessary.

## Controls in the disposable session

| Control | Behavior |
| --- | --- |
| Super + Esc or `ctl settings` | Toggle Settings. Sway owns the shortcut so idle desktop surfaces never need keyboard focus. |
| Tab, Up / Down, Enter | Change page, select an item, apply it. You can also click the controls. |
| Wallpaper | Preview a picture or select solid black. Esc discards an uncommitted selection. The current image stays visible on a failed preview. |
| Sidebar | Toggle the extra audio output or game mode button. Reopen the right sidebar to see the change. |
| `ctl session` or Session in the right sidebar | Open the five simulated actions. Choose an action, then Right and Enter to confirm. Enter alone cancels the confirmation. Esc cancels first, then closes. |

The picker scans the temporary home's `Pictures/Wallpapers` without descending into subdirectories. It examines up to 4,096 entries, lists up to 256 regular PNG/JPEG files in sorted order, and includes the configured background so you can restore it. It decodes only the selected image. The automated scenario supplies synthetic images, including an intentionally unreadable one.

The panel writes only changes to `wallpaper`, `show_audio_toggle` and `show_game_mode_toggle` in `$XDG_CONFIG_HOME/zura-rice-rs/preferences.toml`. These values override the corresponding fields in `config.toml`. The value `"black"` means no image. Writes replace a private file atomically and reject stale or invalid settings. SIGHUP rereads both files. Preferences survive reload within the same temporary home, not the end of the test run.

The confirmation receiver is a Unix datagram socket inside the private runtime. There is no generic command runner or power-action IPC verb. Without a receiver, the menu reports that no action was taken. The trial uses neither a password prompt nor a lock-screen imitation.

## Gates before a separate login trial

The following is a checklist for a future, separately authorized trial, not an installation script. Leave the working desktop as the default. Never fabricate the harness environment to start a login session.

- Implement and review a separate login entry point. Stage a versioned binary and an opt-in Hyprland session for a disposable account, keeping the previous entry and its startup files intact. Verify compositor protocol support and duplicate-instance handling first.
- Run an independent Polkit agent and test an allowed request, a denial and a cancellation. Authentication must stay outside the shell.
- Start Hypridle and Hyprlock independently. Verify manual lock, idle lock, lock before suspend, resume and unlock. Repeat with the Rust shell stopped. Do not enable real suspend or lock controls until these checks pass.
- Bind Super + Esc to the future login client's `ctl settings`. Check launcher, clipboard, emoji, sidebars, screenshots, picker, volume and brightness shortcuts with a real focused app. Start only one clipboard watcher per supported MIME type. Check both text and images with non-sensitive data.
- Confirm unique tray and notification ownership. Test real player and device controls with permission. Connect power actions only to reviewed session services and handle rejection and cancellation. A successful simulation is not proof of these behaviors.
- Measure the release shell **plus required helpers** after warm-up and mixed use. Confirm idle PSS below 150 MiB and CPU below 1% of one core. The headless result alone does not qualify.
- Rehearse rollback before switching: exit the trial session, choose the unchanged Quickshell entry, and verify its shortcuts, lock, clipboard, notifications and tray. Disable and remove only the trial entry, Rust-specific startup hooks and staged binary recorded during installation. Keep user configuration and wallpapers. If the session fails to start, use the original login entry rather than editing it to recover.
