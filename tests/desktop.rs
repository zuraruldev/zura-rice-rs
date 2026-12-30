use chrono::NaiveDate;
use zura_rice_rs::{clock::*, config::Config, wallpaper::*};
#[test]
fn defaults_and_bad_reload() {
    let clean = Config::parse("").unwrap();
    assert_eq!(clean.clock_position, (312, 504));
    for data in ["clock_position=[1,-1]", "wallpaper=123", "unknown=true"] {
        assert!(Config::parse(data).is_err());
    }
    assert_eq!(
        Config::parse("clock_position=[9,10]")
            .unwrap()
            .clock_position,
        (9, 10)
    );
    assert_eq!(clamp_position((312, 504), (230, 130), (320, 200)), (90, 70));
    assert_eq!(clamp_position((312, 504), (230, 130), (16, 17)), (0, 0));
}
#[test]
fn minute_and_day_rollover() {
    let dt = NaiveDate::from_ymd_opt(2026, 12, 31)
        .unwrap()
        .and_hms_opt(23, 59, 59)
        .unwrap();
    let midnight = ClockFace::at(dt + chrono::Duration::seconds(1));
    assert_eq!(midnight.time, "00:00");
    assert_eq!(midnight.date, "FRI · 01 JAN");
    assert_eq!(ClockFace::at(dt).time, "23:59");
    assert_eq!(ClockFace::at(dt).date, "THU · 31 DEC");
}
#[test]
fn cover_crops_instead_of_stretching() {
    let img = image::RgbaImage::from_fn(4, 2, |x, _| image::Rgba([x as u8, 0, 0, 255]));
    let fitted = fit_cover(img.into(), 2, 2).unwrap();
    assert_eq!(fitted.dimensions(), (2, 2));
    assert_eq!(fitted[(0, 0)][0], 1);
    assert_eq!(fitted[(1, 1)][0], 2);
    let exact = image::RgbImage::from_pixel(3, 2, image::Rgb([12, 34, 56]));
    let preserved = fit_cover(exact.into(), 3, 2).unwrap();
    assert_eq!(preserved.dimensions(), (3, 2));
    assert_eq!(preserved[(0, 0)].0, [12, 34, 56, 255]);
    assert!(load(std::path::Path::new("no-such-image.png"), (1920, 1080)).is_err());
}
#[test]
fn rejects_invalid_dimensions_and_relative_files() {
    assert!(Config::parse("wallpaper='relative.png'").is_err());
    for (w, h) in [(0, 1), (4, 0), (8192, 8192)] {
        assert!(fit_cover(image::DynamicImage::new_rgb8(1, 1), w, h).is_err());
    }
    let fitted = fit_cover(image::DynamicImage::new_rgb8(20, 80), 192, 108).unwrap();
    assert_eq!(fitted.len(), 192 * 108 * 4);
}

#[test]
fn reload_errors_name_the_invalid_field_not_the_private_value() {
    let err = Config::parse("clock_position = 'private-value'").unwrap_err();
    assert!(err.contains("clock_position"));
    assert!(!err.contains("private-value"));
}
#[test]
fn rejects_oversized_inputs_before_parsing() {
    assert!(Config::parse(&" ".repeat(65537)).is_err());
}
#[test]
fn validates_custom_capture_commands_and_emoji_path() {
    assert!(Config::parse("snip_command = ['/usr/bin/grim']").is_ok());
    assert!(Config::parse("snip_command = ['grim', '-g', '0,0 10x10']").is_ok());
    let sidebar_cfg = Config::parse(
        "show_audio_toggle = true\nshow_game_mode_toggle = true\ninhibit_command = ['/usr/bin/sleep', '60']",
    )
    .unwrap();
    assert!(sidebar_cfg.show_audio_toggle);
    assert!(sidebar_cfg.show_game_mode_toggle);
    assert_eq!(
        sidebar_cfg.inhibit_command.as_deref(),
        Some(&["/usr/bin/sleep".to_string(), "60".to_string()][..])
    );
    for bad in [
        "snip_command = []",
        "snip_command = ['']",
        "snip_command = [' grim ']",
        "snip_command = ['./evil']",
        "snip_command = ['sub/tool']",
        "snip_command = ['..']",
        "inhibit_command = ['./bad']",
        r#"color_picker_command = ["foo\u0000bar"]"#,
        "emoji_file = 'relative.txt'",
    ] {
        assert!(Config::parse(bad).is_err(), "expected err for {bad}");
    }
}

#[test]
fn validates_optional_session_commands_and_keeps_error_fields_clean() {
    let cfg = Config::parse(
        "lock_command = ['/usr/bin/loginctl', 'lock-session']\n\
         logout_command = ['hyprctl', 'dispatch', 'exit']\n\
         suspend_command = ['systemctl', 'suspend']\n\
         reboot_command = ['systemctl', 'reboot']\n\
         shutdown_command = ['systemctl', 'poweroff']\n",
    )
    .unwrap();
    assert_eq!(
        cfg.lock_command.as_deref(),
        Some(&["/usr/bin/loginctl".to_string(), "lock-session".to_string()][..])
    );
    assert_eq!(
        cfg.logout_command.as_deref(),
        Some(
            &[
                "hyprctl".to_string(),
                "dispatch".to_string(),
                "exit".to_string()
            ][..]
        )
    );
    assert_eq!(
        cfg.suspend_command.as_deref(),
        Some(&["systemctl".to_string(), "suspend".to_string()][..])
    );
    assert_eq!(
        cfg.reboot_command.as_deref(),
        Some(&["systemctl".to_string(), "reboot".to_string()][..])
    );
    assert_eq!(
        cfg.shutdown_command.as_deref(),
        Some(&["systemctl".to_string(), "poweroff".to_string()][..])
    );
    for bad in [
        "lock_command = []",
        "logout_command = ['./rel']",
        "suspend_command = ['']",
        "reboot_command = ['sub/bin']",
        "reboot_command = ['/usr/bin/../bin/reboot']",
        "reboot_command = ['/usr/bin/']",
        r#"reboot_command = ["/usr/bin/re\u001bboot"]"#,
        r#"shutdown_command = ["bad\u0000arg"]"#,
    ] {
        assert!(Config::parse(bad).is_err(), "expected err for {bad}");
    }
    let err = Config::parse("lock_command = 'secret-value'").unwrap_err();
    assert!(err.contains("lock_command"));
    assert!(!err.contains("secret-value"));
}
