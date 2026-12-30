use zura_rice_rs::cli::{Invocation, help_text, version_text};
use zura_rice_rs::ipc::Command;
use zura_rice_rs::session::{LoginEnv, Session, SessionEnv, SessionMode};
fn isolated() -> SessionEnv {
    SessionEnv {
        runtime: "/unit/run".into(),
        display: "nested-0".into(),
        bus: "unix:path=/unit/run/bus".into(),
        host_runtime: "/run/user/123".into(),
        host_display: "wayland-0".into(),
        host_bus: "unix:path=/run/user/123/bus".into(),
        host_ipc: false,
    }
}
fn login() -> LoginEnv {
    LoginEnv {
        runtime: "/run/user/1000".into(),
        display: "wayland-1".into(),
        bus: "unix:path=/run/user/1000/bus".into(),
        wayland_socket: false,
        config_root: Some("/home/tester/.config".into()),
    }
}
#[test]
fn rejects_inherited_session() {
    let good = isolated();
    assert!(Session::validate(&good).is_ok());
    for bad in [
        SessionEnv {
            bus: "unix:path=/unit/run/other".into(),
            ..isolated()
        },
        SessionEnv {
            bus: "unix:path=/unit/run/bus,guid=wrong".into(),
            ..isolated()
        },
        SessionEnv {
            bus: good.host_bus.clone(),
            ..isolated()
        },
        SessionEnv {
            runtime: good.host_runtime.clone(),
            ..isolated()
        },
        SessionEnv {
            display: good.host_display.clone(),
            ..isolated()
        },
        SessionEnv {
            host_ipc: true,
            ..isolated()
        },
        SessionEnv {
            host_bus: String::new(),
            ..isolated()
        },
        SessionEnv {
            display: "../wayland-0".into(),
            ..isolated()
        },
    ] {
        assert!(Session::validate(&bad).is_err());
    }
}

#[test]
fn validates_explicit_login_environment() {
    assert!(Session::validate_login(&login()).is_ok());
    assert!(
        Session::validate_login(&LoginEnv {
            display: "/run/user/1000/wayland-1".into(),
            ..login()
        })
        .is_ok()
    );
    assert!(
        Session::validate_login(&LoginEnv {
            bus: "unix:path=/run/user/1000/bus,guid=abc123".into(),
            ..login()
        })
        .is_ok()
    );
    for bad in [
        LoginEnv {
            runtime: String::new(),
            ..login()
        },
        LoginEnv {
            runtime: "relative/run".into(),
            ..login()
        },
        LoginEnv {
            runtime: "/run/user/1000\0bad".into(),
            ..login()
        },
        LoginEnv {
            runtime: "/run/user/1000/".into(),
            ..login()
        },
        LoginEnv {
            display: String::new(),
            ..login()
        },
        LoginEnv {
            display: ".".into(),
            ..login()
        },
        LoginEnv {
            display: "..".into(),
            ..login()
        },
        LoginEnv {
            display: "../wayland-1".into(),
            ..login()
        },
        LoginEnv {
            display: "/run/user/1000/wayland-1/".into(),
            ..login()
        },
        LoginEnv {
            display: "/run/user/1000//wayland-1".into(),
            ..login()
        },
        LoginEnv {
            display: "/tmp/wayland-1".into(),
            ..login()
        },
        LoginEnv {
            display: "sub/wayland-1".into(),
            ..login()
        },
        LoginEnv {
            display: "wayland-1\0bad".into(),
            ..login()
        },
        LoginEnv {
            wayland_socket: true,
            ..login()
        },
        LoginEnv {
            bus: String::new(),
            ..login()
        },
        LoginEnv {
            bus: "unix:".into(),
            ..login()
        },
        LoginEnv {
            bus: "unix:abstract=/tmp/bus".into(),
            ..login()
        },
        LoginEnv {
            bus: "unix:path=/run/user/1000/bus;tcp:host=127.0.0.1,port=1".into(),
            ..login()
        },
        LoginEnv {
            bus: "unix:path=/run/user/1000/bus,guid=not-hex!".into(),
            ..login()
        },
        LoginEnv {
            bus: "tcp:host=127.0.0.1,port=1234".into(),
            ..login()
        },
        LoginEnv {
            bus: "unix:path=/run/user/1000/bus\nfoo".into(),
            ..login()
        },
        LoginEnv {
            config_root: None,
            ..login()
        },
        LoginEnv {
            config_root: Some(String::new()),
            ..login()
        },
        LoginEnv {
            config_root: Some("relative/.config".into()),
            ..login()
        },
    ] {
        assert!(Session::validate_login(&bad).is_err());
    }
}

#[test]
fn cli_parses_isolated_default_and_explicit_login_flag() {
    assert_eq!(
        Invocation::parse(&[] as &[&str]).unwrap(),
        Invocation::Daemon(SessionMode::Isolated)
    );
    assert_eq!(
        Invocation::parse(&["--login"]).unwrap(),
        Invocation::Daemon(SessionMode::Login)
    );
    assert_eq!(
        Invocation::parse(&["ctl", "status"]).unwrap(),
        Invocation::Ctl {
            mode: SessionMode::Isolated,
            command: Command::Status,
        }
    );
    assert_eq!(
        Invocation::parse(&["ctl", "--login", "settings"]).unwrap(),
        Invocation::Ctl {
            mode: SessionMode::Login,
            command: Command::Settings,
        }
    );
    assert_eq!(
        Invocation::parse(&["--login", "ctl", "osd", "volume", "42"]).unwrap(),
        Invocation::Ctl {
            mode: SessionMode::Login,
            command: Command::OsdVolume {
                percent: 42,
                muted: false,
            },
        }
    );
    for help_args in [
        &["--help"][..],
        &["-h"][..],
        &["ctl", "--help"][..],
        &["ctl", "--login", "-h"][..],
        &["--login", "--help"][..],
    ] {
        assert_eq!(Invocation::parse(help_args).unwrap(), Invocation::Help);
    }
    assert_eq!(
        Invocation::parse(&["--version"]).unwrap(),
        Invocation::Version
    );
    assert_eq!(Invocation::parse(&["-V"]).unwrap(), Invocation::Version);
    assert!(help_text().contains("--login"));
    assert!(version_text().contains("zura-rice-rs"));

    for bad in [
        &["--unknown"][..],
        &["--login", "--login"][..],
        &["--login", "ctl", "--login", "status"][..],
        &["ctl"][..],
        &["ctl", "--login"][..],
        &["ctl", "status", "--login"][..],
        &["--login", "extra"][..],
        &["extra"][..],
    ] {
        assert!(Invocation::parse(bad).is_err(), "expected err for {bad:?}");
    }
}
