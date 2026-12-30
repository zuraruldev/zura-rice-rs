use zura_rice_rs::tray::model::*;
#[test]
fn hover_popup_and_dismiss() {
    let hidden = TrayState::default();
    assert_eq!(hidden.input_width(), 2);
    let (empty, _) = hidden.transition(Event::Enter(false));
    assert_eq!(empty, hidden);
    let (bar, _) = hidden.transition(Event::Enter(true));
    assert!(bar.input_width() > 2);
    let (menu, _) = bar.transition(Event::Open(7));
    assert_eq!(menu.transition(Event::Leave).0, menu);
    let (closed, effect) = menu.transition(Event::Select {
        revision: 7,
        id: 4,
        enabled: true,
    });
    assert_eq!(effect, Effect::Click(4));
    assert_eq!(closed, hidden);
    assert_eq!(
        closed
            .transition(Event::Select {
                revision: 7,
                id: 4,
                enabled: true
            })
            .1,
        Effect::None
    );
    for event in [
        Event::Select {
            revision: 8,
            id: 4,
            enabled: true,
        },
        Event::Select {
            revision: 7,
            id: 4,
            enabled: false,
        },
    ] {
        assert_eq!(menu.transition(event).1, Effect::None);
    }
    assert_eq!(menu.transition(Event::Dismiss).0, hidden);
    assert_eq!(bar.transition(Event::Leave).0, hidden);
}
#[test]
fn rectangular_pixmap_and_limits() {
    use zura_rice_rs::tray::bus::icon;
    assert!(icon(24, 16, vec![255; 24 * 16 * 4]).is_some());
    for (w, h) in [(0, 1), (-1, 3), (513, 4), (3, 3), (3, 9999)] {
        assert!(icon(w, h, vec![]).is_none());
    }
}
#[test]
fn disabled_or_removed_items_are_rejected() {
    use zura_rice_rs::tray::bus::{Entry, selectable};
    let leaf = Entry {
        submenu: false,
        id: 9,
        enabled: true,
        checked: true,
        separator: false,
        label: "item".into(),
        children: vec![],
    };
    assert!(!selectable(
        &[Entry {
            submenu: true,
            ..leaf.clone()
        }],
        9
    ));
    let parent = Entry {
        id: 2,
        children: vec![leaf.clone()],
        ..leaf.clone()
    };
    assert!(selectable(std::slice::from_ref(&parent), 9));
    assert!(!selectable(std::slice::from_ref(&parent), 2));
    assert!(!selectable(
        &[Entry {
            enabled: false,
            ..parent
        }],
        9
    ));
    assert!(!selectable(
        &[Entry {
            separator: true,
            ..leaf
        }],
        9
    ));
    assert!(!selectable(&[], 9));
}
