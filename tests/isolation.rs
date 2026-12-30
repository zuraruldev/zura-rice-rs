use zura_rice_rs::session::{Session, SessionEnv};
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
