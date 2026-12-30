# zura-rice-rs · Rust + Iced desktop shell

**Approved design · 30 December 2026**

Build an independent Hyprland shell that matches the current pitch-black desktop on an 8 GB laptop. First establish whether the core is light enough and the tray reliable enough to justify rebuilding the remaining panels. **Approval starts local development of the core only.** No installation into the live session, remote publication, or edits to the existing Quickshell repository.

## First prototype

- **Desktop:** Target the built-in 1920 × 1080 display at scale 1. Show the merged Teto wallpaper once, without a sticker, border or parallax. Scale to cover without distortion. Select the image through a local setting; fall back to black if missing. Keep personal paths and media out of Git.
- **NoirClock:** Start at the live logical position (312, 504), not the recording position. Use light 92 px Space Grotesk numerals, a one-pixel rule with a 28 px highlight, and a tracked uppercase 13 px monospace date. Match the 24-hour local time. Refresh on minute boundaries and resync after resume or clock changes. Report font substitutions in visual comparisons.
- **Appearance:** Black background (#000000), primary text #F5F5F5, secondary text #B3B3B3. No keyboard focus on the desktop or idle bar. Normal clicks and scrolling work outside the tray.
- **Bar:** The hidden bar receives pointer events only in the leftmost two logical pixels. Hover reveals the lower-left tray without resizing windows. Super alone and screenshot shortcuts never reveal it. Keep it open while moving into its menu; hide after leaving both. No empty panel when no apps are present. Workspaces, battery, audio and network indicators are deferred until after checkpoint 1.
- **App menus:** Primary click activates the app as advertised. Secondary click opens its real menu. Discord’s Quit must invoke the app-provided action exactly once, never kill a process. Respect disabled entries, separators, checkmarks, submenus, updates and removal. Escape and outside click dismiss the menu and restore focus. Do not invent Quit when an app omits it.

## Approaches and architecture

**Chosen: Rust + Iced, software rendering first.** Iced supplies reusable controls for future settings and sidebars. Direct Smithay + tiny-skia gives tighter buffer control but requires custom controls, focus and text interaction. Rust + GTK4 adds a toolkit and layer-shell dependency. No performance winner has been measured.

Create a separate `zura-rice-rs` repository in the local projects directory after approval. The working Quickshell profile is a behavioral reference, not a runtime dependency or an automatic conversion target. Keep configuration, fixtures and build outputs independent. Preserve license notices for reused material. Never copy the private configuration wholesale.

| Part | Responsibility |
|---|---|
| Wayland UI | One event-driven process. Start with [Iced 0.14](https://docs.rs/iced/0.14.0/iced/) and [iced_layershell 0.19.1](https://docs.rs/iced_layershell/0.19.1/iced_layershell/). Select tiny-skia explicitly, inspect resolved features and verify the active renderer. Test transparent corners, popup placement and pointer regions first. No continuous redraw or full-screen input overlay. |
| Background | Decode off the UI thread, fit to output resolution and discard the source buffer. A 4K RGBA copy costs 31.6 MiB. Avoid repainting the wallpaper for hover events. Rescale on resize and clamp the clock into view. |
| Tray | Use [system-tray 0.8.9](https://docs.rs/system-tray/0.8.9/system_tray/) for StatusNotifierItem and DBusMenu; draw menus in Iced. Validate service, current item and menu IDs on activation. Bound icon sizes, drop stale actions and resync on watcher restart. Missing services must not freeze the clock or create retry loops. |
| Optional status | Subscribe to workspace and device changes only when enabled. Fetch an initial snapshot, reconnect with backoff, and refresh after missed events. |
| Configuration | Separate XDG TOML settings with validated defaults. Keep the last valid configuration on reload failure and report the invalid field. Separate UI state from asynchronous desktop adapters for repeatable tests. |

The builder chooses module boundaries, decoder, animation timings and async plumbing. Lock compatible dependencies during implementation. If software rendering breaks transparency, input or the memory budget, stop and compare fixes before changing renderers. Do not silently switch to GPU rendering.

## How to judge checkpoint 1

1. **Isolate the test.** Use a nested compositor advertising layer-shell, an isolated session bus, temporary settings and a synthetic tray app. Verify display, desktop IPC and bus identities before connecting. Never take over live services. If isolation is unavailable, run model and rendering tests only and report the missing integration check.
2. **Exercise the tray.** Test reveal, crossing into a popup, cancellation, updates, stale IDs, reconnect, empty tray and display changes. Use a fixture whose Quit records one event and exits. Compare screenshots with the live layout. Check that Super + Shift + S away from the edge leaves a clean desktop. Never close the user’s Discord. A real Discord trial needs separate permission; a fixture alone cannot establish compatibility.
3. **Measure release builds.** Use the same output, wallpaper and tray workload. Sum Linux PSS for the shell and required helpers, excluding the compositor and fixture. Report peak startup memory separately. Measure median idle PSS over a minute after warm-up and again after 30 minutes and 100 tray open/close cycles. Report CPU as a percentage of one core over the same intervals. Measure optional indicators separately. Earlier Quickshell readings of 308 MiB fresh and 509 MiB after hours are context, not a matched benchmark or proof of a leak.
4. **Decide before expanding.** Target **under 80 MiB idle PSS** for the default core at both checkpoints and **under 1% idle CPU**. Report actual numbers, visual differences and untested behavior. Investigate persistent growth or missed targets before adding panels. Require clean formatting and lint, unit and integration tests, ≥80% line coverage of project code and the isolated desktop flow before calling the core verified.

## Later work, outside the first build

| Checkpoint | Scope |
|---|---|
| Daily overlays | Native app, clipboard and emoji search; notifications and volume/brightness overlays. Keep cliphist as storage, access entries on demand, never log them. Close overlays before invoking grim/slurp or hyprpicker. Preserve shortcuts. |
| Sidebars | Home and media on the left; notifications, sliders and quick controls on the right. Default to the live seven: network, Bluetooth, idle inhibitor, mic, night light, color picker and snip. Keep audio and game mode optional. Load views on demand and release them on close. |
| Independent session | Settings on Super + Esc, wallpaper choice, session controls, installation and rollback instructions. Target **under 150 MiB idle PSS** for the full shell including required helpers. Measure again, do not extrapolate. |

## Conditions for switching

The current setup also handles authentication prompts, notifications, global shortcuts, clipboard updates and locking. Before a separately approved switch, test an independent Polkit agent, Hyprlock through Hypridle (manual, idle, suspend and resume), and replacement shortcut and clipboard hooks in a disposable session. Confirm unique tray and notification ownership and that locking works if the shell stops. No custom password handling.

Preserve the original startup path and test a return to Quickshell. Remove only Rust-owned files on uninstall. Do not publish or change login defaults without separate permission. Multi-monitor polish, dynamic themes, AI panels, a dock and unused desktop widgets are out of scope.

## Review decisions for the first build

- **Scope clarification:** The first build and its benchmark cover wallpaper, clock and tray only. Optional indicators in the architecture above are deferred until after this result, not required to pass it.
- **Runtime checks:** Require both `zwlr_layer_shell_v1` and `wp_viewporter` in the isolated compositor. Use a Tokio-compatible executor for tray subscriptions. Disable theme detection and the clipboard worker in the core. Exercise a grabbed popup and confirm the hidden bar’s input area returns to two pixels after dismissal and resize.
- **Tray compatibility:** Include a non-square icon, a custom tray item object path, dynamic submenus and a changed menu ID. Verify delivery at the receiving test app, not just a successful library return. If an action is misrouted, isolate the failing case and evaluate a targeted D-Bus adapter before expanding the shell.

[Core implementation plan](../plans/2026-12-30-core.md)
