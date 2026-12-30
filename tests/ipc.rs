use iced::futures::StreamExt;
use std::{
    fs,
    os::unix::{fs::PermissionsExt, net::UnixListener as StdUnixListener},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};
use zura_rice_rs::actions::{CaptureState, validate_slurp_geometry};
use zura_rice_rs::ipc::{
    Command, MAX_LINE_BYTES, acquire_instance_lock, bind_socket, listen, send, socket_path,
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
fn ipc_commands_roundtrip_and_parse_args() {
    let cases = [
        (vec!["launcher"], Command::Launcher),
        (vec!["clipboard"], Command::Clipboard),
        (vec!["emoji"], Command::Emoji),
        (vec!["sidebar-left"], Command::SidebarLeft),
        (vec!["settings"], Command::Settings),
        (vec!["session"], Command::Session),
        (vec!["sidebar-right"], Command::SidebarRight),
        (vec!["dnd"], Command::ToggleDnd),
        (vec!["close"], Command::Close),
        (vec!["snip"], Command::Snip),
        (vec!["color-picker"], Command::ColorPicker),
        (
            vec!["osd", "volume", "57"],
            Command::OsdVolume {
                percent: 57,
                muted: false,
            },
        ),
        (
            vec!["osd", "volume", "120", "muted"],
            Command::OsdVolume {
                percent: 120,
                muted: true,
            },
        ),
        (
            vec!["osd", "brightness", "42"],
            Command::OsdBrightness { percent: 42 },
        ),
        (vec!["volume-up"], Command::VolumeStep(5)),
        (vec!["volume-down"], Command::VolumeStep(-5)),
        (vec!["volume-mute"], Command::VolumeMute),
        (vec!["brightness-up"], Command::BrightnessStep(5)),
        (vec!["brightness-down"], Command::BrightnessStep(-5)),
        (
            vec!["dismiss-notification", "9"],
            Command::DismissNotification(9),
        ),
        (vec!["clear-notifications"], Command::ClearNotifications),
        (vec!["status"], Command::Status),
    ];
    for (args, expected) in cases {
        let parsed = Command::from_args(&args).expect("valid args");
        assert_eq!(parsed, expected);
        let wire = parsed.to_wire();
        assert!(wire.len() <= MAX_LINE_BYTES);
        assert_eq!(Command::parse(&wire).expect("valid wire"), expected);
    }
}

#[test]
fn ipc_rejects_invalid_and_oversized_commands() {
    for bad in [
        "",
        "   ",
        "unknown-command",
        "osd volume 151",
        "osd volume -1",
        "osd volume +50",
        "osd brightness 101",
        "osd brightness +10",
        "osd unknown 10",
        "dismiss-notification 0",
        "dismiss-notification +1",
        "dismiss-notification abc",
        "launcher extra",
        "launcher\nclose",
    ] {
        assert!(Command::parse(bad).is_err(), "expected err for {bad:?}");
    }
    let huge = format!("launcher {}", "a".repeat(MAX_LINE_BYTES));
    assert!(Command::parse(&huge).is_err());
}

#[test]
fn slurp_geometry_validation_rejects_malformed_or_zero_boxes() {
    assert_eq!(
        validate_slurp_geometry("12,34 640x480\n").unwrap(),
        "12,34 640x480"
    );
    for bad in [
        "",
        "12,34 0x480",
        "12,34 640x0",
        "-1,34 640x480",
        "+1,34 640x480",
        "4294967295,0 10x10",
        "12,34 640x480; rm -rf /",
        "12,34 640x480 extra",
        "not-a-geometry",
    ] {
        assert!(
            validate_slurp_geometry(bad).is_err(),
            "expected err for {bad:?}"
        );
    }
}

#[test]
fn capture_state_prevents_overlapping_invocations() {
    let mut state = CaptureState::default();
    assert!(!state.is_active());
    assert!(state.begin());
    assert!(state.is_active());
    assert!(!state.begin());
    state.finish();
    assert!(!state.is_active());
    assert!(state.begin());
}

#[test]
fn ipc_live_socket_roundtrip_permissions_clobber_and_oversized_guard() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let dir = TempDir::new("ipc-live");
        let sock = socket_path(&dir.0);

        let sock_srv = sock.clone();
        let server = tokio::spawn(async move {
            let mut stream = std::pin::pin!(listen(&sock_srv));
            if let Some(req) = stream.next().await {
                assert_eq!(req.command, Command::Status);
                req.responder.respond("search=false mode=Apps");
            }
            if let Some(req) = stream.next().await {
                // Drop responder without replying to verify daemon timeout error
                drop(req);
            }
        });

        // Wait for socket bind
        for _ in 0..50 {
            if sock.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        // Verify strict 0600 mode
        let mode = fs::symlink_metadata(&sock).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // Live instance cannot be clobbered by a second bind_socket call
        assert!(bind_socket(&sock).await.is_err());

        // Normal roundtrip succeeds
        let reply = send(&sock, &Command::Status).await.unwrap();
        assert_eq!(reply, "search=false mode=Apps");

        // Oversized whitespace-padded line (> 512 B) is rejected instead of truncated
        let mut raw = UnixStream::connect(&sock).await.unwrap();
        let padded = format!("launcher {}\n", " ".repeat(600));
        raw.write_all(padded.as_bytes()).await.unwrap();
        let mut reader = BufReader::new(raw);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        assert!(line.starts_with("err:"), "unexpected reply: {line:?}");

        // Dropped responder returns err instead of fake "ok"
        let err_reply = send(&sock, &Command::Launcher).await.unwrap();
        assert!(
            err_reply.starts_with("err:"),
            "expected error reply, got {err_reply:?}"
        );

        server.await.unwrap();
    });
}

#[test]
fn ipc_client_rejects_eof_without_reply_and_non_sockets() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let dir = TempDir::new("ipc-eof");
        let regular = dir.0.join("not-a-sock");
        fs::write(&regular, b"hi").unwrap();
        assert!(send(&regular, &Command::Status).await.is_err());

        let sock = socket_path(&dir.0);
        let listener = StdUnixListener::bind(&sock).unwrap();
        fs::set_permissions(&sock, fs::Permissions::from_mode(0o600)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::UnixListener::from_std(listener).unwrap();
        let dropper = tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                drop(stream);
            }
        });
        assert!(send(&sock, &Command::Status).await.is_err());
        dropper.await.unwrap();
    });
}

#[test]
fn ipc_cannot_select_files_or_confirm_session_actions() {
    for bad in [
        "settings /foo.png",
        "session lock",
        "shutdown",
        "session confirm",
        "settings reboot",
    ] {
        assert!(Command::parse(bad).is_err());
    }
}

#[test]
fn instance_lock_prevents_concurrent_daemons_and_rejects_symlinks() {
    let dir = TempDir::new("ipc-single");
    let first = acquire_instance_lock(&dir.0).expect("first lock succeeds");
    let err = acquire_instance_lock(&dir.0).unwrap_err();
    assert!(err.contains("already running"), "unexpected err: {err}");

    // Dropping the lock immediately allows a clean restart
    drop(first);
    let second = acquire_instance_lock(&dir.0).expect("reacquire after exit");
    drop(second);

    // Symlinked lockfile or non-0700 parent dir is rejected
    let lock_path = dir.0.join("zura-rice-rs.lock");
    fs::remove_file(&lock_path).unwrap();
    let target = dir.0.join("target");
    fs::write(&target, b"").unwrap();
    std::os::unix::fs::symlink(&target, &lock_path).unwrap();
    assert!(acquire_instance_lock(&dir.0).is_err());

    fs::remove_file(&lock_path).unwrap();
    fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(acquire_instance_lock(&dir.0).is_err());
}
