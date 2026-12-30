use zbus::zvariant::{OwnedValue, StructureBuilder};
use zura_rice_rs::notifications::{
    dbus::parse_image_hint,
    model::{CloseReason, IncomingNotification, NotificationStore, Urgency, decode_hint_image},
};
use zura_rice_rs::osd::model::{
    OsdKind, OsdState, parse_brightnessctl_machine, parse_wpctl_volume,
};

fn incoming(summary: &str, urgency: Urgency) -> IncomingNotification {
    incoming_from(Some(":1.10"), summary, urgency)
}

fn incoming_from(sender: Option<&str>, summary: &str, urgency: Urgency) -> IncomingNotification {
    IncomingNotification {
        sender: sender.map(str::to_string),
        app_name: "TestApp".into(),
        replaces_id: 0,
        summary: summary.into(),
        body: "Body text".into(),
        actions: vec![("default".into(), "Open".into())],
        urgency,
        expire_timeout_ms: -1,
        icon: None,
    }
}

#[test]
fn notification_store_allocates_replaces_bounds_and_expires() {
    let mut store = NotificationStore::default();
    assert!(store.is_empty());

    let out1 = store.push(incoming("First", Urgency::Normal));
    assert_eq!(out1.id, 1);
    assert_eq!(out1.expire_ms, Some(5000));
    assert!(out1.evicted.is_empty());
    assert_eq!(store.visible().len(), 1);

    // Same sender replaces existing notification in place with new revision
    let mut repl = incoming("First updated", Urgency::Critical);
    repl.replaces_id = out1.id;
    let out2 = store.push(repl);
    assert_eq!(out2.id, out1.id);
    assert_eq!(out2.expire_ms, None);
    assert!(out2.revision > out1.revision);
    assert_eq!(store.visible()[0].summary, "First updated");

    // Different sender cannot overwrite another app's notification or close it
    let mut spoof = incoming_from(Some(":1.99"), "Spoofed", Urgency::Normal);
    spoof.replaces_id = out1.id;
    let spoof_out = store.push(spoof);
    assert_ne!(spoof_out.id, out1.id);
    assert!(
        store
            .dismiss_by_sender(out1.id, Some(":1.99"), CloseReason::Closed)
            .is_none()
    );
    assert_eq!(
        store.dismiss_by_sender(spoof_out.id, Some(":1.99"), CloseReason::Closed),
        Some((spoof_out.id, CloseReason::Closed))
    );

    // Stale expiration epoch does nothing
    assert!(store.expire(out1.id, out1.revision).is_none());
    assert_eq!(store.visible().len(), 1);

    // Dismissing removes popup and emits reason
    assert_eq!(
        store.dismiss(out1.id, CloseReason::Dismissed),
        Some((out1.id, CloseReason::Dismissed))
    );
    assert!(store.is_empty());

    // Push 6 notifications: 6th evicts the oldest and reports its ID
    let mut evicted_count = 0;
    for i in 0..8 {
        let res = store.push(incoming(&format!("Note {i}"), Urgency::Low));
        evicted_count += res.evicted.len();
    }
    assert_eq!(store.visible().len(), 5);
    assert_eq!(evicted_count, 3);

    // Pushing past 64 keeps history bounded at 64
    for i in 0..70 {
        store.push(incoming(&format!("Burst {i}"), Urgency::Low));
    }
    assert_eq!(store.history_len(), 64);

    // Truncates oversized summary and body
    let mut huge = incoming(&"S".repeat(400), Urgency::Normal);
    huge.body = "B".repeat(1200);
    let huge_out = store.push(huge);
    let latest = store
        .visible()
        .iter()
        .find(|n| n.id == huge_out.id)
        .unwrap();
    assert_eq!(latest.summary.chars().count(), 160);
    assert_eq!(latest.body.chars().count(), 512);

    // Clear all returns every visible ID with Dismissed reason and clears history
    let cleared = store.clear_all();
    assert_eq!(cleared.len(), 5);
    assert!(store.is_empty());
    assert_eq!(store.history_len(), 0);

    // Do Not Disturb suppresses popup toasts while recording into Notification Center history
    assert!(!store.is_dnd());
    assert!(store.toggle_dnd());
    let dnd_out = store.push(incoming("Quiet Alert", Urgency::Critical));
    assert!(dnd_out.id > 0);
    assert_eq!(dnd_out.expire_ms, None);
    assert!(store.is_empty());
    assert_eq!(store.history_len(), 1);
    assert_eq!(store.history()[0].summary, "Quiet Alert");
    // Dismissing an unseen DND notification from history emits NotificationClosed once
    assert_eq!(
        store.dismiss_history(dnd_out.id),
        Some((dnd_out.id, CloseReason::Dismissed))
    );
    assert_eq!(store.history_len(), 0);

    // clear_visible dismisses popups without wiping Notification Center history,
    // and later dismissing that already-closed item from history does not re-emit Closed.
    store.set_dnd(false);
    let shown = store.push(incoming("Visible", Urgency::Normal));
    assert_eq!(store.visible().len(), 1);
    assert_eq!(
        store.clear_visible(),
        vec![(shown.id, CloseReason::Dismissed)]
    );
    assert!(store.is_empty());
    assert_eq!(store.history_len(), 1);
    assert_eq!(store.dismiss_history(shown.id), None);
    assert_eq!(store.history_len(), 0);

    // CloseNotification by matching sender removes from both visible popups and history
    let by_sender = store.push(incoming_from(Some(":1.77"), "SenderClose", Urgency::Normal));
    assert_eq!(
        store.dismiss_by_sender(by_sender.id, Some(":1.77"), CloseReason::Closed),
        Some((by_sender.id, CloseReason::Closed))
    );
    assert!(store.is_empty());
    assert_eq!(store.history_len(), 0);
}

#[test]
fn notification_image_decoder_handles_rgb_rgba_and_bounds() {
    let rgb = vec![10, 20, 30, 40, 50, 60];
    assert!(decode_hint_image(2, 1, 6, false, 8, 3, &rgb).is_some());
    let rgba = vec![10, 20, 30, 255, 40, 50, 60, 255];
    assert!(decode_hint_image(2, 1, 8, true, 8, 4, &rgba).is_some());
    // Oversized / invalid / absurd rowstride
    assert!(decode_hint_image(257, 1, 1028, true, 8, 4, &[]).is_none());
    assert!(decode_hint_image(2, 1, 4, true, 8, 4, &rgba).is_none());
    assert!(decode_hint_image(2, 1, 8, true, 16, 4, &rgba).is_none());
    assert!(decode_hint_image(2, 2, 1000, true, 8, 4, &vec![0u8; 2000]).is_none());

    // Valid zvariant image-data structure parses cleanly
    let valid_struct = StructureBuilder::new()
        .add_field(2i32)
        .add_field(1i32)
        .add_field(8i32)
        .add_field(true)
        .add_field(8i32)
        .add_field(4i32)
        .add_field(rgba.clone())
        .build()
        .unwrap();
    let valid_val = OwnedValue::try_from(zbus::zvariant::Value::from(valid_struct)).unwrap();
    assert!(parse_image_hint(&valid_val).is_some());

    // Excessive rowstride hint rejected before pixel decoding
    let bad_struct = StructureBuilder::new()
        .add_field(2i32)
        .add_field(2i32)
        .add_field(500_000i32)
        .add_field(true)
        .add_field(8i32)
        .add_field(4i32)
        .add_field(rgba)
        .build()
        .unwrap();
    let bad_val = OwnedValue::try_from(zbus::zvariant::Value::from(bad_struct)).unwrap();
    assert!(parse_image_hint(&bad_val).is_none());
}

#[test]
fn osd_parsers_and_epoch_timeout_guard() {
    assert_eq!(parse_wpctl_volume("Volume: 0.57\n"), Some((57, false)));
    assert_eq!(
        parse_wpctl_volume("Volume: 1.25 [MUTED]\n"),
        Some((125, true))
    );
    assert_eq!(parse_wpctl_volume("Volume: 2.50"), Some((150, false)));
    assert_eq!(parse_wpctl_volume("invalid"), None);

    assert_eq!(
        parse_brightnessctl_machine("intel_backlight,backlight,2688,14%,19200\n"),
        Some(14)
    );
    assert_eq!(parse_brightnessctl_machine("bad"), None);

    let mut osd = OsdState::default();
    let e1 = osd.show(OsdKind::Volume {
        percent: 50,
        muted: false,
    });
    let e2 = osd.show(OsdKind::Brightness { percent: 70 });
    assert!(e2 > e1);
    assert!(!osd.expire(e1));
    assert_eq!(osd.active, Some(OsdKind::Brightness { percent: 70 }));
    assert!(osd.expire(e2));
    assert_eq!(osd.active, None);
}
