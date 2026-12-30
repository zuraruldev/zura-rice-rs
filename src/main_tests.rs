use super::*;
use zura_rice_rs::notifications::model::{IncomingNotification, Urgency};
use zura_rice_rs::sidebar::model::{LeftPage, QuickToggleId};

pub(crate) fn app() -> App {
    App::new(PathBuf::from("/tmp/zura-unit.sock"), SessionMode::Isolated).0
}

pub(crate) fn login_app() -> App {
    App::new(PathBuf::from("/tmp/zura-unit.sock"), SessionMode::Login).0
}

#[test]
fn stale_decode_cannot_replace_current_image() {
    let mut app = app();
    let image = Handle::from_rgba(1, 1, vec![0, 0, 0, 255]);
    let _ = app.update(Message::Wallpaper(app.generation, Ok(image.clone())));
    let _ = app.update(Message::Wallpaper(app.generation - 1, Err("late".into())));
    assert_eq!(app.wallpaper.as_ref().map(Handle::id), Some(image.id()));
    let _ = app.update(Message::Wallpaper(app.generation, Err("unreadable".into())));
    assert!(app.wallpaper.is_none());
}

#[test]
fn crossing_to_popup_invalidates_pending_hide() {
    let mut app = app();
    app.popup = Some(Id::unique());
    app.state = TrayState::Menu(42);
    // Grab-induced Leave on the bar before entering the popup must not dismiss the menu.
    let epoch = app.pointer_epoch;
    let _ = app.update(Message::Leave);
    let _ = app.update(Message::LeftBoth(epoch));
    assert!(app.popup.is_some());

    // Entering the popup arms leave-both dismissal; crossing back to the bar cancels it.
    let _ = app.update(Message::PopupEnter);
    let entered_epoch = app.pointer_epoch;
    let _ = app.update(Message::PopupLeave);
    let _ = app.update(Message::Enter);
    let _ = app.update(Message::LeftBoth(entered_epoch));
    assert!(app.popup.is_some());
    let _ = app.update(Message::LeftBoth(app.pointer_epoch));
    assert!(app.popup.is_none());
}

#[test]
fn removal_dismisses_menu_and_rejects_clicks() {
    let mut app = app();
    let _ = app.update(Message::Menu(3));
    assert_eq!(app.popup, None);
    let item = Item {
        target: Target {
            registration: ":1.9/Item".into(),
            owner: ":1.9".into(),
            path: "/Item".into(),
            menu: Some("/Menu".into()),
            revision: 3,
            entries: vec![],
        },
        name: "Fixture".into(),
        icon: None,
        only_menu: true,
    };
    let _ = app.items(vec![item.clone()]);
    let _ = app.update(Message::Enter);
    let _ = app.update(Message::Primary(0));
    assert!(app.popup.is_some());
    let _ = app.choose(0, 99);
    let _ = app.choose(app.revision, 99);
    assert!(app.popup.is_some());
    let _ = app.items(vec![Item {
        target: Target {
            owner: ":1.10".into(),
            ..item.target.clone()
        },
        ..item
    }]);
    assert_eq!(app.popup, None);
    assert_eq!(app.state, TrayState::Hidden);
}

#[test]
fn snip_closes_all_active_overlays_and_clears_clipboard() {
    let mut app = app();
    let _ = app.open_search(SearchMode::Clipboard);
    app.popup = Some(Id::unique());
    app.search.set_clipboard(vec![ClipEntry {
        id: "1".into(),
        raw_line: "1\tsecret".into(),
        preview: "secret".into(),
        is_image: false,
    }]);
    let _ = app.show_osd(OsdKind::Volume {
        percent: 45,
        muted: false,
    });
    let _ = app.notifications.push(IncomingNotification {
        sender: Some(":1.42".into()),
        app_name: "Test".into(),
        replaces_id: 0,
        summary: "Hi".into(),
        body: String::new(),
        actions: vec![],
        urgency: Urgency::Normal,
        expire_timeout_ms: -1,
        icon: None,
    });
    app.notif_win = Some(Id::unique());
    assert!(app.popup.is_some());
    assert!(app.search_win.is_some());
    assert!(app.osd_win.is_some());
    assert!(app.notif_win.is_some());

    // Trigger Snip via IPC and verify all overlays close & pending capture waits for Closed acks
    let (tx1, mut rx1) = tokio::sync::oneshot::channel();
    let _ = app.handle_ipc(IpcRequest {
        command: ipc::Command::Snip,
        responder: ipc::Responder::from_sender(tx1),
    });
    assert_eq!(rx1.try_recv().ok().as_deref(), Some("ok"));
    assert!(app.popup.is_none());
    assert!(app.search_win.is_none());
    assert!(app.search.clipboard_is_empty());
    assert!(app.osd_win.is_none());
    assert!(app.notif_win.is_none());
    assert!(app.notifications.is_empty());
    // Notification Center history is preserved across screenshot capture
    assert_eq!(app.notifications.history_len(), 1);
    assert!(app.capture.is_active());
    assert!(app.pending_capture.is_some());

    // Overlapping ColorPicker is rejected while Snip is active
    let (tx2, mut rx2) = tokio::sync::oneshot::channel();
    let _ = app.handle_ipc(IpcRequest {
        command: ipc::Command::ColorPicker,
        responder: ipc::Responder::from_sender(tx2),
    });
    assert_eq!(
        rx2.try_recv().ok().as_deref(),
        Some("err: capture already active")
    );
}

#[test]
fn sidebars_are_mutually_exclusive_and_close_before_capture() {
    let mut app = app();
    let _ = app.open_left_sidebar();
    assert!(app.left_sidebar.is_open());
    assert!(app.left_win.is_some());

    // Tab cycles Left Sidebar page cleanly
    let left_id = app.left_win.unwrap();
    let _ = app.update(Message::CycleOverlayTab(left_id));
    assert_eq!(app.left_sidebar.page(), LeftPage::Media);

    // Opening Right Sidebar closes Left Sidebar
    let _ = app.open_right_sidebar();
    assert!(!app.left_sidebar.is_open());
    assert!(app.left_win.is_none());
    assert!(app.right_sidebar.is_open());
    assert!(app.right_win.is_some());

    // Triggering Snip from Right Sidebar quick toggle closes Right Sidebar and waits for Closed
    let right_id = app.right_win.unwrap();
    let _ = app.handle_quick_toggle(QuickToggleId::Snip);
    assert!(!app.right_sidebar.is_open());
    assert!(app.right_win.is_none());
    assert!(app.capture.is_active());
    assert!(
        app.pending_capture
            .as_ref()
            .is_some_and(|p| p.waiting.contains(&right_id) && p.waiting.contains(&left_id))
    );

    // Failing closed on capture timeout aborts capture without firing probe
    let cap_epoch = app.capture_epoch;
    let _ = app.on_capture_fallback(cap_epoch);
    assert!(!app.capture.is_active());
    assert!(app.pending_capture.is_none());

    // Live IdleInhibitor state and active slider drags cannot be overwritten by SidebarSystemLoaded
    let mut app2 = self::app();
    let _ = app2.open_right_sidebar();
    app2.config.inhibit_command = Some(vec!["/usr/bin/sleep".into(), "30".into()]);
    let _ = app2.handle_quick_toggle(QuickToggleId::Caffeine);
    assert!(app2.right_sidebar.system.caffeine_active);
    let _ = app2.update(Message::RightSidebarBrightnessChange(82));
    let _ = app2.update(Message::RightSidebarVolumeChange(64));
    let epoch = app2.sidebar_system_epoch;
    let stale = SidebarSystemState {
        caffeine_active: false,
        brightness_percent: 20,
        volume_percent: 10,
        ..SidebarSystemState::default()
    };
    let _ = app2.update(Message::SidebarSystemLoaded(epoch, stale));
    assert!(app2.right_sidebar.system.caffeine_active);
    assert_eq!(app2.right_sidebar.system.brightness_percent, 82);
    assert_eq!(app2.right_sidebar.system.volume_percent, 64);
    app2.inhibitor.stop();
}

#[test]
fn tray_popup_closes_open_sidebars_and_blocks_during_capture() {
    let mut app = app();
    let item = Item {
        target: Target {
            registration: ":1.9/Item".into(),
            owner: ":1.9".into(),
            path: "/Item".into(),
            menu: Some("/Menu".into()),
            revision: 3,
            entries: vec![],
        },
        name: "Fixture".into(),
        icon: None,
        only_menu: true,
    };
    let _ = app.items(vec![item]);
    let _ = app.open_right_sidebar();
    assert!(app.right_sidebar.is_open());

    // Hovering left edge while a sidebar is open must NOT reveal tray bar
    let _ = app.update(Message::Enter);
    assert_eq!(app.state, TrayState::Hidden);

    // If tray bar was already visible when open() is invoked, opening tray menu closes sidebars
    app.state = TrayState::Bar;
    let _ = app.open(0);
    assert!(app.popup.is_some());
    assert!(!app.right_sidebar.is_open());
    assert!(app.right_win.is_none());

    // Tray popup cannot open while capture is active
    let _ = app.start_capture(true);
    assert!(app.popup.is_none());
    app.state = TrayState::Bar;
    let _ = app.open(0);
    assert!(app.popup.is_none());
}

#[test]
fn trailing_popup_and_sidebar_resizes_are_not_the_desktop() {
    let mut first = app();
    let desktop = Id::unique();
    let old = Id::unique();
    let _ = first.update(Message::Resize(desktop, iced::Size::new(1920., 1080.)));
    first.popup = Some(old);
    let _ = first.close();
    let _ = first.update(Message::Resize(old, iced::Size::new(238., 170.)));
    assert_eq!(first.size, (1920, 1080));

    let mut fresh = app();
    let _ = fresh.open_right_sidebar();
    let right_id = fresh.right_win.unwrap();
    let _ = fresh.close_right_sidebar();
    let _ = fresh.update(Message::Resize(right_id, iced::Size::new(400., 1060.)));
    assert_eq!(fresh.desktop, None);
    assert_eq!(fresh.size, (1920, 1080));
}

#[test]
fn retired_overlay_resize_cannot_become_desktop() {
    let mut app = app();
    let _ = app.open_search(SearchMode::Apps);
    let search_id = app.search_win.unwrap();
    let _ = app.close_search();
    let _ = app.update(Message::Resize(search_id, iced::Size::new(560., 440.)));
    assert_eq!(app.desktop, None);
    assert_eq!(app.size, (1920, 1080));
}

#[test]
fn settings_release_focus_and_wait_for_capture_acknowledgement() {
    use crate::settings::{Input, Page};
    let mut app = app();
    let _ = app.open_search(SearchMode::Clipboard);
    let _ = app.open_settings(Page::Wallpaper);
    assert!(!app.search.is_open());
    let id = app.settings.as_ref().unwrap().id;
    let _ = app.update(Message::Resize(id, iced::Size::new(740., 500.)));
    assert_eq!(app.desktop, None);
    let _ = app.update(Message::CycleOverlayTab(id));
    assert_eq!(app.settings.as_ref().unwrap().page, Page::Sidebar);
    let _ = app.open_right_sidebar();
    assert!(app.settings.is_none());
    let _ = app.open_settings(Page::Session);
    assert!(app.right_win.is_none());
    let id = app.settings.as_ref().unwrap().id;
    let _ = app.update(Message::SettingsInput(id, Input::Activate));
    assert!(app.settings.as_ref().unwrap().pending.is_some());
    let _ = app.update(Message::Dismiss);
    assert!(app.settings.as_ref().unwrap().pending.is_none());
    let _ = app.start_capture(false);
    assert!(app.settings.is_none());
    assert!(app.pending_capture.as_ref().unwrap().waiting.contains(&id));
    let _ = app.open_settings(Page::Session);
    assert!(app.settings.is_none());
}

#[test]
fn late_settings_events_cannot_change_a_reopened_panel() {
    use crate::settings::{Input, Page};
    let mut app = app();
    let _ = app.open_settings(Page::Session);
    let old = app.settings.as_ref().unwrap().id;
    let _ = app.update(Message::Closed(old));
    let _ = app.open_settings(Page::Session);
    let _ = app.update(Message::SettingsInput(old, Input::Activate));
    let _ = app.update(Message::SettingsChoices(old, Ok(vec!["old.png".into()])));
    let panel = app.settings.as_ref().unwrap();
    assert!(panel.pending.is_none());
    assert!(panel.files.is_empty());
    let _ = app.open_search(SearchMode::Apps);
    assert!(app.settings.is_none());
}

#[test]
fn saving_blocks_accidental_dismissal_and_defers_reload() {
    let mut app = app();
    let _ = app.open_settings(Page::Sidebar);
    let id = app.settings_id().unwrap();
    let _ = app.settings_input(id, Input::Activate);
    let _ = app.update(Message::Dismiss);
    assert_eq!(app.settings_id(), Some(id));
    let _ = app.update(Message::Reload);
    assert!(app.reload_pending);
    let _ = app.settings_saved(Err("write failed"));
    assert!(!app.reload_pending && !app.saving_settings);
}

#[test]
fn wallpaper_errors_do_not_hide_session_or_sidebar_hints() {
    let mut app = app();
    let _ = app.open_settings(Page::Wallpaper);
    let id = app.settings_id().unwrap();
    let _ = app.settings_input(id, Input::Page(Page::Session));
    let _ = app.update(Message::SettingsChoices(id, Err("unavailable".into())));
    assert!(app.settings.as_ref().unwrap().notice().is_none());
    let _ = app.settings_input(id, Input::Page(Page::Wallpaper));
    assert!(app.settings.as_ref().unwrap().notice().is_some());
}

#[test]
fn status_marks_login_mode_without_altering_isolated_format() {
    let mut iso = app();
    let (tx1, mut rx1) = tokio::sync::oneshot::channel();
    let _ = iso.handle_ipc(IpcRequest {
        command: ipc::Command::Status,
        responder: ipc::Responder::from_sender(tx1),
    });
    let iso_reply = rx1.try_recv().unwrap();
    assert!(!iso_reply.contains("session=login"));

    let mut log = login_app();
    let (tx2, mut rx2) = tokio::sync::oneshot::channel();
    let _ = log.handle_ipc(IpcRequest {
        command: ipc::Command::Status,
        responder: ipc::Responder::from_sender(tx2),
    });
    let log_reply = rx2.try_recv().unwrap();
    assert!(log_reply.ends_with(" session=login"));
}
