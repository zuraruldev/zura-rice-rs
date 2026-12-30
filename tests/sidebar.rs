use chrono::NaiveDate;
use std::collections::HashMap;
use zbus::zvariant::{OwnedValue, Value};
use zura_rice_rs::sidebar::{
    calendar::CalendarMonth,
    controls::{
        IdleInhibitor, format_uptime, parse_bluetoothctl, parse_nmcli_wifi, parse_uptime_seconds,
        parse_wpctl_mic,
    },
    model::{
        LeftPage, LeftSidebarState, QuickToggleId, RightSidebarState, SidebarSystemState,
        enabled_toggles,
    },
    mpris::{
        MAX_META_CHARS, MediaPlayer, PlaybackStatus, format_duration, is_mpris_bus_name,
        parse_mpris_metadata, sanitize_display_text,
    },
};

#[test]
fn calendar_grid_handles_leap_years_rollover_and_today() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
    let dec = CalendarMonth::from_date(today);
    assert_eq!(dec.title(), "December 2026");
    assert!(dec.is_current(today));

    let weeks = dec.weeks(today);
    // Dec 1, 2026 is Tuesday -> index 0 is Monday Nov 30, index 1 is Dec 1
    assert_eq!(weeks[0][0].day, 30);
    assert!(!weeks[0][0].in_month);
    assert_eq!(weeks[0][1].day, 1);
    assert!(weeks[0][1].in_month);

    let today_cells: Vec<_> = weeks.iter().flatten().filter(|d| d.is_today).collect();
    assert_eq!(today_cells.len(), 1);
    assert_eq!(today_cells[0].day, 30);

    // Year rollover Dec -> Jan and Jan -> Dec
    let jan = dec.next();
    assert_eq!(
        jan,
        CalendarMonth {
            year: 2027,
            month: 1
        }
    );
    assert!(!jan.is_current(today));
    assert_eq!(jan.prev(), dec);

    // Leap year February 2028 has 29 days; non-leap 2026 has 28
    let feb_leap = CalendarMonth {
        year: 2028,
        month: 2,
    }
    .weeks(today);
    let feb_days: Vec<u32> = feb_leap
        .iter()
        .flatten()
        .filter(|d| d.in_month)
        .map(|d| d.day)
        .collect();
    assert_eq!(feb_days.len(), 29);
    assert_eq!(*feb_days.last().unwrap(), 29);

    let feb_norm = CalendarMonth {
        year: 2026,
        month: 2,
    }
    .weeks(today);
    let norm_days: Vec<u32> = feb_norm
        .iter()
        .flatten()
        .filter(|d| d.in_month)
        .map(|d| d.day)
        .collect();
    assert_eq!(norm_days.len(), 28);

    // Extreme years/dates and out-of-range fields clamp safely without panicking
    let max_m = CalendarMonth {
        year: 262_142,
        month: 12,
    };
    assert_eq!(
        max_m.next(),
        CalendarMonth {
            year: 9999,
            month: 12
        }
    );
    assert_eq!(max_m.weeks(NaiveDate::MAX).len(), 6);
    let min_m = CalendarMonth {
        year: -262_143,
        month: 0,
    };
    assert_eq!(min_m.prev(), CalendarMonth { year: 1, month: 1 });
    assert_eq!(min_m.weeks(NaiveDate::MIN).len(), 6);
}

#[test]
fn mpris_metadata_parsing_duration_and_bus_validation() {
    assert!(is_mpris_bus_name("org.mpris.MediaPlayer2.spotify"));
    assert!(is_mpris_bus_name(
        "org.mpris.MediaPlayer2.firefox.instance_1"
    ));
    assert!(!is_mpris_bus_name("org.mpris.MediaPlayer2."));
    assert!(!is_mpris_bus_name("org.mpris.MediaPlayer2..foo"));
    assert!(!is_mpris_bus_name("org.mpris.MediaPlayer2.foo."));
    assert!(!is_mpris_bus_name("org.freedesktop.Notifications"));
    assert!(!is_mpris_bus_name("org.mpris.MediaPlayer2.bad;name"));

    assert_eq!(
        sanitize_display_text("  Hi\u{202E}\x07\nThere\t!  ", 32),
        "Hi There !"
    );

    assert_eq!(format_duration(0), "0:00");
    assert_eq!(format_duration(-500), "0:00");
    assert_eq!(format_duration(125_000_000), "2:05");
    assert_eq!(format_duration(3_665_000_000), "1:01:05");

    let mut meta: HashMap<String, OwnedValue> = HashMap::new();
    meta.insert(
        "xesam:title".into(),
        OwnedValue::try_from(Value::from("T".repeat(300))).unwrap(),
    );
    meta.insert(
        "xesam:artist".into(),
        OwnedValue::try_from(Value::from(vec!["", "  ", "Artist A", "Artist B"])).unwrap(),
    );
    meta.insert(
        "xesam:album".into(),
        OwnedValue::try_from(Value::from("Pitch Black")).unwrap(),
    );
    meta.insert(
        "mpris:length".into(),
        OwnedValue::try_from(Value::from(180_000_000i64)).unwrap(),
    );

    let (title, artist, album, length) = parse_mpris_metadata(&meta);
    assert_eq!(title.chars().count(), MAX_META_CHARS);
    assert_eq!(artist, "Artist A, Artist B");
    assert_eq!(album, "Pitch Black");
    assert_eq!(length, 180_000_000);

    let player = MediaPlayer {
        bus_name: "org.mpris.MediaPlayer2.test".into(),
        identity: "Test".into(),
        title: "Track".into(),
        artist: "Band".into(),
        album: String::new(),
        status: PlaybackStatus::Playing,
        position_us: 90_000_000,
        length_us: 180_000_000,
    };
    assert!((player.progress() - 0.5).abs() < 1e-5);
    assert_eq!(player.summary_line(), "Track · Band");
}

#[test]
fn system_parsers_and_toggle_defaults_work_accurately() {
    assert_eq!(parse_uptime_seconds("30341.25 233615.09\n"), Some(30341));
    assert_eq!(parse_uptime_seconds("bad"), None);
    assert_eq!(format_uptime(45), "0m");
    assert_eq!(format_uptime(3660), "1h 1m");
    assert_eq!(format_uptime(90060), "1d 1h 1m");

    assert_eq!(
        parse_nmcli_wifi("disabled\n", "wifi:connected:Home\n"),
        (false, String::new())
    );
    assert_eq!(
        parse_nmcli_wifi("enabled\n", "wifi:connected:Office\\:5G\n"),
        (true, "Office:5G".into())
    );
    assert_eq!(
        parse_nmcli_wifi("enabled\n", "wifi:disconnected:\n"),
        (true, String::new())
    );

    let bt_show = "Controller AA:BB\n\tPowered: yes\n";
    let bt_conn = "Device 11:22:33:44:55:66 Sony WH-1000XM5\n";
    assert_eq!(
        parse_bluetoothctl(bt_show, bt_conn),
        (true, 1, "Sony WH-1000XM5".into())
    );
    assert_eq!(
        parse_bluetoothctl("Controller AA:BB\n\tPowered: no\n", bt_conn),
        (false, 0, String::new())
    );

    assert_eq!(parse_wpctl_mic("Volume: 0.70 [MUTED]\n"), Some(true));
    assert_eq!(parse_wpctl_mic("Volume: 0.70\n"), Some(false));
    assert_eq!(parse_wpctl_mic("Translate ID error"), None);

    // Default live seven toggles; optional audio and game mode off by default
    let defaults = enabled_toggles(false, false);
    assert_eq!(defaults.len(), 7);
    assert!(!defaults.contains(&QuickToggleId::AudioOutput));
    assert!(!defaults.contains(&QuickToggleId::GameMode));

    let full = enabled_toggles(true, true);
    assert_eq!(full.len(), 9);
    assert!(full.contains(&QuickToggleId::AudioOutput));
    assert!(full.contains(&QuickToggleId::GameMode));

    let mut sys = SidebarSystemState::default();
    assert_eq!(sys.network_subtitle(), "Off");
    assert_eq!(sys.bluetooth_subtitle(), "Off");
    assert_eq!(sys.mic_subtitle(), "Unavailable");
    sys.wifi_enabled = true;
    sys.wifi_ssid = "Studio".into();
    assert_eq!(sys.network_subtitle(), "Studio");
}

#[test]
fn sidebar_states_and_idle_inhibitor_lifecycle() {
    let mut left = LeftSidebarState::default();
    assert!(!left.is_open());
    left.open();
    assert_eq!(left.page(), LeftPage::Home);
    left.toggle_page();
    assert_eq!(left.page(), LeftPage::Media);
    left.set_players(vec![MediaPlayer {
        bus_name: "org.mpris.MediaPlayer2.one".into(),
        identity: "One".into(),
        title: "Song".into(),
        artist: String::new(),
        album: String::new(),
        status: PlaybackStatus::Paused,
        position_us: 0,
        length_us: 0,
    }]);
    assert_eq!(left.players().len(), 1);
    left.close();
    assert!(left.players().is_empty());

    let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
    let mut right = RightSidebarState::default();
    right.open(today);
    right.next_month();
    assert_eq!(
        right.calendar,
        CalendarMonth {
            year: 2027,
            month: 1
        }
    );
    right.jump_today(today);
    assert_eq!(
        right.calendar,
        CalendarMonth {
            year: 2026,
            month: 12
        }
    );

    // Idle inhibitor starts and cleanly stops + reaps its child process
    let mut inh = IdleInhibitor::default();
    assert!(!inh.is_active());
    let custom = vec!["/usr/bin/sleep".to_string(), "30".to_string()];
    assert!(inh.toggle(Some(&custom)).unwrap());
    assert!(inh.is_active());
    assert!(!inh.toggle(Some(&custom)).unwrap());
    assert!(!inh.is_active());
}
