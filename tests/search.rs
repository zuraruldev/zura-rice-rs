use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use zura_rice_rs::search::{
    apps::{parse_desktop_entry, parse_exec, scan_applications_in},
    clipboard::{parse_cliphist_line, parse_cliphist_output},
    emoji::{builtin_emojis, load_emojis, parse_emoji_text},
    model::{AppEntry, ClipEntry, EmojiEntry, SearchAction, SearchMode, SearchState, fuzzy_score},
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("zura-{tag}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn fuzzy_scoring_ranks_prefix_over_substring_over_subsequence() {
    let prefix = fuzzy_score("kit", "Kitty Terminal").unwrap();
    let word = fuzzy_score("term", "Kitty Terminal").unwrap();
    let subseq = fuzzy_score("ktl", "Kitty Terminal").unwrap();
    assert!(prefix > word);
    assert!(word > subseq);
    assert!(fuzzy_score("zzz", "Kitty Terminal").is_none());
    assert!(fuzzy_score("", "Anything").is_some());
}

#[test]
fn desktop_exec_strips_field_codes_and_respects_quotes_without_shell() {
    assert_eq!(
        parse_exec(r#"kitty --title "My Term 100% done" %U %% --flag='https://a%20b'"#).unwrap(),
        vec![
            "kitty",
            "--title",
            "My Term 100% done",
            "%",
            "--flag=https://a%20b"
        ]
    );
    assert_eq!(
        parse_exec("/usr/bin/obsidian %u").unwrap(),
        vec!["/usr/bin/obsidian"]
    );
    assert!(parse_exec("").is_err());
    assert!(parse_exec("%u %F").is_err());
    assert!(parse_exec("%u /bin/sh").is_err());
    assert!(parse_exec("-flag /bin/sh").is_err());
    assert!(parse_exec("kitty\0arg").is_err());
    assert!(parse_exec("kitty \\").is_err());
    assert!(parse_exec(r#"kitty "unterminated"#).is_err());
}

#[test]
fn desktop_entry_parser_filters_hidden_and_nodisplay() {
    let valid = "\
[Desktop Entry]
Type=Application
Name=Kitty
GenericName=Terminal Emulator
Exec=kitty %u
Path=/tmp
Keywords=shell;console;
Terminal=false
";
    let app = parse_desktop_entry("kitty.desktop", valid).expect("valid desktop file");
    assert_eq!(app.name, "Kitty");
    assert_eq!(app.exec, vec!["kitty"]);
    assert_eq!(app.work_dir, Some(PathBuf::from("/tmp")));
    assert!(!app.terminal);
    assert!(app.keywords.contains("shell"));

    let missing_try_exec = "\
[Desktop Entry]
Type=Application
Name=Missing
Exec=foo
TryExec=/nonexistent/zura-binary-that-does-not-exist
";
    assert!(parse_desktop_entry("missing.desktop", missing_try_exec).is_none());

    let hidden = "[Desktop Entry]\nType=Application\nName=Hidden\nExec=foo\nNoDisplay=true\n";
    assert!(parse_desktop_entry("hidden.desktop", hidden).is_none());

    let link = "[Desktop Entry]\nType=Link\nName=Link\nURL=https://example.com\n";
    assert!(parse_desktop_entry("link.desktop", link).is_none());

    let hi = TempDir::new("apps-hi");
    let lo = TempDir::new("apps-lo");
    fs::write(lo.0.join("kitty.desktop"), valid).unwrap();
    fs::write(lo.0.join("shadowed.desktop"), valid).unwrap();
    fs::write(hi.0.join("shadowed.desktop"), hidden).unwrap();
    let found = scan_applications_in(&[hi.0.clone(), lo.0.clone()]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "kitty.desktop");
}

#[test]
fn cliphist_parser_detects_text_and_binary_images_and_redacts_debug() {
    let out = "42\thello world\n41\t[[ binary data 12 KiB png 1920x1080 ]]\nbadline\n\n";
    let entries = parse_cliphist_output(out);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id, "42");
    assert_eq!(entries[0].preview, "hello world");
    assert!(!entries[0].is_image);
    assert_eq!(entries[1].id, "41");
    assert!(entries[1].is_image);
    assert!(parse_cliphist_line("notanid\tfoo").is_none());

    // Debug output must redact secret clipboard contents
    let debugged = format!("{:?}", entries[0]);
    assert!(!debugged.contains("hello world"));
    assert!(debugged.contains("redacted"));
}

#[test]
fn emoji_catalog_supports_builtin_and_fuzzel_script_format() {
    let builtin = builtin_emojis();
    assert!(builtin.len() >= 100);
    assert!(builtin.iter().any(|e| e.glyph == "🔥"));

    let script =
        "#!/bin/bash\necho ignore\n### DATA ###\n😀 grinning face smile\n🚀 rocket launch\n";
    let parsed = parse_emoji_text(script);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].glyph, "😀");
    assert!(parsed[1].description.contains("rocket"));

    let plain = "🎉 party celebration\n";
    let parsed_plain = parse_emoji_text(plain);
    assert_eq!(parsed_plain.len(), 1);
    assert_eq!(parsed_plain[0].glyph, "🎉");

    let dir = TempDir::new("emoji");
    let custom = dir.0.join("emojis.txt");
    fs::write(&custom, plain).unwrap();
    assert_eq!(load_emojis(Some(&custom)).len(), 1);
    // Missing file falls back cleanly to built-ins
    assert!(load_emojis(Some(&dir.0.join("missing.txt"))).len() >= 100);
}

#[test]
fn search_state_clears_clipboard_on_close_and_mode_switch_and_navigates() {
    let mut state = SearchState::default();
    state.set_apps(vec![
        AppEntry {
            id: "alpha.desktop".into(),
            name: "Alpha".into(),
            generic_name: String::new(),
            exec: vec!["alpha".into()],
            terminal: false,
            keywords: String::new(),
            work_dir: None,
        },
        AppEntry {
            id: "kitty.desktop".into(),
            name: "Kitty".into(),
            generic_name: "Terminal".into(),
            exec: vec!["kitty".into()],
            terminal: false,
            keywords: String::new(),
            work_dir: None,
        },
    ]);
    state.set_emojis(vec![EmojiEntry {
        glyph: "🔥".into(),
        description: "fire hot".into(),
    }]);

    state.open(SearchMode::Clipboard);
    state.set_clipboard(vec![
        ClipEntry {
            id: "9".into(),
            raw_line: "9\tsensitive-token".into(),
            preview: "sensitive-token".into(),
            is_image: false,
        },
        ClipEntry {
            id: "8".into(),
            raw_line: "8\tsecond".into(),
            preview: "second".into(),
            is_image: false,
        },
    ]);
    assert_eq!(state.filtered().len(), 2);
    state.move_selection(1);
    assert_eq!(
        state.activate_selected(),
        SearchAction::CopyClip("8".into())
    );
    assert_eq!(
        state.delete_selected(),
        SearchAction::DeleteClip("8\tsecond".into())
    );

    // Switching away from Clipboard clears clipboard entries immediately.
    state.set_mode(SearchMode::Apps);
    assert!(state.clipboard_is_empty());
    state.set_query("kit".into());
    assert_eq!(state.filtered().len(), 1);
    match state.activate_selected() {
        SearchAction::LaunchApp(app) => assert_eq!(app.name, "Kitty"),
        other => panic!("unexpected action: {other:?}"),
    }

    // Re-populating clipboard and closing must drop entries from memory.
    state.set_mode(SearchMode::Clipboard);
    state.set_clipboard(vec![ClipEntry {
        id: "7".into(),
        raw_line: "7\tsecret".into(),
        preview: "secret".into(),
        is_image: false,
    }]);
    state.close();
    assert!(!state.is_open());
    assert!(state.clipboard_is_empty());

    // Emoji selection
    state.open(SearchMode::Emoji);
    state.set_query("fire".into());
    assert_eq!(
        state.activate_selected(),
        SearchAction::CopyEmoji("🔥".into())
    );
}
