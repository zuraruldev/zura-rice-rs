use std::{
    env, fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt, symlink},
    path::Path,
    process::Command,
};
use zura_rice_rs::{
    config::Config,
    preferences::{choices, read_config, save},
    wallpaper,
};

// Run each case in its own process: changing HOME in a multithreaded test is unsafe.
fn isolated(name: &str, run: impl FnOnce(&Path)) {
    if env::var_os("ZURA_PREFERENCES_CASE").as_deref() == Some(name.as_ref()) {
        run(&env::current_dir().unwrap());
        return;
    }
    let dir = env::temp_dir().join(format!("zura-prefs-{}-{name}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let status = Command::new(env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .current_dir(&dir)
        .env("HOME", &dir)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("ZURA_PREFERENCES_CASE", name)
        .status();
    fs::remove_dir_all(&dir).unwrap();
    assert!(status.unwrap().success());
}

#[test]
fn first_save_uses_defaults_and_writes_only_changed_fields() {
    isolated(
        "first_save_uses_defaults_and_writes_only_changed_fields",
        |home| {
            let initial = read_config().unwrap();
            assert_eq!(initial, Config::default());
            save(&initial, &initial).unwrap();
            assert!(!home.join("config").exists());
            let next = Config {
                show_audio_toggle: true,
                ..initial.clone()
            };
            save(&initial, &next).unwrap();
            let dir = home.join("config/zura-rice-rs");
            let prefs = dir.join("preferences.toml");
            assert_eq!(dir.metadata().unwrap().mode() & 0o777, 0o700);
            assert_eq!(prefs.metadata().unwrap().mode() & 0o777, 0o600);
            assert_eq!(
                fs::read_to_string(&prefs).unwrap().trim(),
                "show_audio_toggle = true"
            );
            assert_eq!(read_config().unwrap(), next);
            assert!(!dir.join("config.toml").exists());
        },
    );
}

fn config_dir(home: &Path) -> std::path::PathBuf {
    let dir = home.join("config/zura-rice-rs");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)
        .unwrap();
    dir
}

#[test]
fn repeated_saves_preserve_commands_and_unedited_overrides() {
    isolated(
        "repeated_saves_preserve_commands_and_unedited_overrides",
        |home| {
            let dir = config_dir(home);
            let config = dir.join("config.toml");
            let base = "# keep me\nwallpaper='/original.png'\nsnip_command = ['grim', '-g', '0,0 1x1']\nlock_command = ['/usr/bin/loginctl', 'lock-session']\nshow_audio_toggle=true\n";
            fs::write(&config, base).unwrap();
            let initial = read_config().unwrap();
            let black = Config {
                wallpaper: None,
                ..initial.clone()
            };
            save(&initial, &black).unwrap();
            assert_eq!(read_config().unwrap(), black);
            let prefs = dir.join("preferences.toml");
            let old_inode = fs::File::open(&prefs).unwrap();
            let changed = Config {
                show_game_mode_toggle: true,
                ..black.clone()
            };
            save(&black, &changed).unwrap();
            assert_ne!(
                old_inode.metadata().unwrap().ino(),
                prefs.metadata().unwrap().ino()
            );
            assert_eq!(read_config().unwrap(), changed);
            assert_eq!(fs::read_to_string(&config).unwrap(), base);
            assert!(
                !fs::read_to_string(&prefs)
                    .unwrap()
                    .contains("show_audio_toggle")
            );
            assert!(save(&black, &initial).is_err());
            assert_eq!(read_config().unwrap(), changed);
            fs::write(&config, base.replace("true", "false")).unwrap();
            assert!(save(&changed, &black).is_err());
            let reloaded = read_config().unwrap();
            assert!(!reloaded.show_audio_toggle);
            let image = Config {
                wallpaper: Some(home.join("quote'\".png")),
                ..reloaded.clone()
            };
            save(&reloaded, &image).unwrap();
            assert_eq!(read_config().unwrap(), image);
            let bad = Config {
                snip_command: None,
                ..image.clone()
            };
            assert!(save(&image, &bad).is_err());
            let bad_lock = Config {
                lock_command: Some(vec!["/usr/bin/false".into()]),
                ..image.clone()
            };
            assert!(save(&image, &bad_lock).is_err());
            let bad = Config {
                wallpaper: Some("relative.jpg".into()),
                ..image.clone()
            };
            assert!(save(&image, &bad).is_err());
            assert_eq!(read_config().unwrap(), image);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        },
    );
}

#[test]
fn choices_are_sorted_bounded_and_include_the_base_once() {
    isolated(
        "choices_are_sorted_bounded_and_include_the_base_once",
        |home| {
            assert!(choices().unwrap().is_empty());
            let config = config_dir(home).join("config.toml");
            let original = home.join("initial.png");
            let base = format!("wallpaper='{}'", original.display());
            fs::write(&config, &base).unwrap();
            assert_eq!(choices().unwrap(), std::slice::from_ref(&original));
            let folder = home.join("Pictures/Wallpapers");
            fs::create_dir_all(folder.join("nested.png")).unwrap();
            for name in [
                "b.jpg",
                "c.JPEG",
                "a.png",
                "bad.gif",
                "noext",
                "nested.png/other.png",
            ] {
                fs::write(folder.join(name), "").unwrap();
            }
            symlink(folder.join("b.jpg"), folder.join("link.png")).unwrap();
            rustix::fs::mkfifoat(
                rustix::fs::CWD,
                folder.join("pipe.png"),
                rustix::fs::Mode::RWXU,
            )
            .unwrap();
            let sorted = [
                folder.join("a.png"),
                folder.join("b.jpg"),
                folder.join("c.JPEG"),
            ];
            let files = choices().unwrap();
            assert_eq!(&files[..3], &sorted);
            assert_eq!(&files[3..], std::slice::from_ref(&original));
            fs::write(&config, format!("wallpaper='{}'", sorted[0].display())).unwrap();
            assert_eq!(choices().unwrap(), sorted);
            fs::write(&config, base).unwrap();
            for index in 0..280 {
                fs::write(folder.join(format!("extra-{index:03}.png")), "").unwrap();
            }
            let files = choices().unwrap();
            assert_eq!(files.len(), 257);
            assert!(files[..256].is_sorted());
            assert_eq!(files.last(), Some(&original));
            fs::rename(&folder, home.join("moved")).unwrap();
            symlink(home.join("moved"), &folder).unwrap();
            assert!(choices().is_err());
        },
    );
}

#[test]
fn load_allows_configured_link_but_not_replaced_entries_or_pipes() {
    isolated(
        "load_allows_configured_link_but_not_replaced_entries_or_pipes",
        |home| {
            let source = home.join("source.png");
            image::RgbaImage::new(2, 2).save(&source).unwrap();
            let link = home.join("background.png");
            symlink(&source, &link).unwrap();
            assert!(wallpaper::load(&link, (1, 1)).is_err());
            let config = config_dir(home).join("config.toml");
            fs::write(config, format!("wallpaper='{}'", link.display())).unwrap();
            assert_eq!(choices().unwrap(), std::slice::from_ref(&link));
            assert_eq!(wallpaper::load(&link, (1, 1)).unwrap().dimensions(), (1, 1));
            let pipe = home.join("pipe.png");
            rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RWXU).unwrap();
            assert!(wallpaper::load(&pipe, (1, 1)).is_err());
            assert!(wallpaper::load(home, (1, 1)).is_err());
        },
    );
}

#[test]
fn invalid_overrides_never_get_overwritten() {
    isolated("invalid_overrides_never_get_overwritten", |home| {
        let dir = config_dir(home);
        let path = dir.join("preferences.toml");
        let initial = Config::default();
        let next = Config {
            show_game_mode_toggle: true,
            ..initial.clone()
        };
        let denied = || {
            assert!(!read_config().unwrap_err().contains("private-value"));
            assert!(save(&initial, &next).is_err());
        };
        for data in [
            "show_audio_toggle = 'private-value'",
            "snip_command = ['private-value']",
            "wallpaper = 'relative.png'",
            r#"wallpaper = "/path\u0000file.png""#,
            "[",
            &" ".repeat(65_537),
        ] {
            fs::write(&path, data).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            denied();
            assert_eq!(fs::read_to_string(&path).unwrap(), data);
        }
        fs::write(&path, "").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        denied();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let other = home.join("target.toml");
        fs::hard_link(&path, &other).unwrap();
        denied();
        fs::remove_file(&path).unwrap();
        symlink(&other, &path).unwrap();
        denied();
        assert_eq!(fs::read_to_string(&other).unwrap(), "");
        fs::remove_file(&path).unwrap();
        rustix::fs::mkfifoat(rustix::fs::CWD, &path, rustix::fs::Mode::RWXU).unwrap();
        denied();
        fs::remove_file(&path).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
        denied();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let moved = home.join("moved");
        fs::rename(&dir, &moved).unwrap();
        symlink(&moved, &dir).unwrap();
        denied();
        assert!(!path.exists());
    });
}

#[test]
fn locked_directory_and_staged_symlinks_fail_closed() {
    isolated("locked_directory_and_staged_symlinks_fail_closed", |home| {
        let dir = config_dir(home);
        let lock = fs::File::open(&dir).unwrap();
        lock.try_lock().unwrap();
        let initial = read_config().unwrap();
        let next = Config {
            show_audio_toggle: true,
            ..initial.clone()
        };
        assert!(save(&initial, &next).is_err());
        drop(lock);
        let other = home.join("important");
        fs::write(&other, "keep me").unwrap();
        let tmp = dir.join(format!(".preferences.{}.tmp", std::process::id()));
        symlink(&other, &tmp).unwrap();
        assert!(save(&initial, &next).is_err());
        assert_eq!(fs::read_to_string(&other).unwrap(), "keep me");
        assert_eq!(read_config().unwrap(), initial);
        assert!(tmp.is_symlink());
    });
}

#[test]
fn bad_ui_preferences_cannot_discard_configured_commands() {
    isolated(
        "bad_ui_preferences_cannot_discard_configured_commands",
        |home| {
            let dir = config_dir(home);
            fs::write(
                dir.join("config.toml"),
                "snip_command=['private-probe']\ninhibit_command=['private-inhibitor']\n",
            )
            .unwrap();
            let overrides = dir.join("preferences.toml");
            fs::write(&overrides, "broken = true").unwrap();
            fs::set_permissions(overrides, fs::Permissions::from_mode(0o600)).unwrap();
            assert!(read_config().is_err());
            let initial = zura_rice_rs::preferences::startup_config().unwrap();
            assert_eq!(initial.snip_command.unwrap(), ["private-probe"]);
            assert_eq!(initial.inhibit_command.unwrap(), ["private-inhibitor"]);
        },
    );
}
