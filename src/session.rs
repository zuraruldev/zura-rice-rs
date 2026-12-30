use std::{
    env, fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
};

pub fn current_uid() -> Result<u32, String> {
    Ok(rustix::process::geteuid().as_raw())
}

/// Tunes glibc's allocator to bound per-thread arenas and keep large transient
/// image/font buffers mmapped so they return to the OS immediately on drop.
///
/// # Safety
/// Must be called once at process startup before spawning any additional threads,
/// because glibc `mallopt(3)` is MT-Unsafe (`const:mallopt`).
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub unsafe fn tune_allocator() {
    use std::ffi::c_int;
    use std::sync::Once;

    const M_MMAP_THRESHOLD: c_int = -3;
    const M_ARENA_MAX: c_int = -8;
    static ONCE: Once = Once::new();
    unsafe extern "C" {
        fn mallopt(param: c_int, value: c_int) -> c_int;
    }
    ONCE.call_once(|| {
        // SAFETY: Caller guarantees single-threaded invocation at process entry;
        // constants match glibc <malloc.h>.
        unsafe {
            let _ = mallopt(M_ARENA_MAX, 2);
            let _ = mallopt(M_MMAP_THRESHOLD, 128 * 1024);
        }
    });
}

/// No-op allocator hook on non-glibc targets.
///
/// # Safety
/// Same startup contract as the glibc implementation.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub unsafe fn tune_allocator() {}

pub fn verify_private_dir(path: &Path) -> Result<(), String> {
    let bytes = path.as_os_str().as_encoded_bytes();
    if bytes.len() > 1 && bytes.ends_with(b"/") {
        return Err("trailing slash not allowed on private directory".into());
    }
    let meta = fs::symlink_metadata(path).map_err(|e| format!("directory check failed: {e}"))?;
    let uid = current_uid()?;
    if !meta.file_type().is_dir() || meta.uid() != uid || (meta.mode() & 0o077) != 0 {
        return Err("expected a private 0700 directory owned by current user".into());
    }
    Ok(())
}
use wayland_client::{
    Connection, Dispatch, QueueHandle, globals::registry_queue_init, protocol::wl_registry,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionMode {
    Isolated,
    Login,
}

pub struct SessionEnv {
    pub runtime: String,
    pub display: String,
    pub bus: String,
    pub host_runtime: String,
    pub host_display: String,
    pub host_bus: String,
    pub host_ipc: bool,
}

pub struct LoginEnv {
    pub runtime: String,
    pub display: String,
    pub bus: String,
    pub wayland_socket: bool,
    pub config_root: Option<String>,
}

fn parse_login_bus_path(bus: &str) -> Result<&str, &'static str> {
    if bus.contains(['\0', '\r', '\n', ';', '%']) {
        return Err("invalid DBUS_SESSION_BUS_ADDRESS");
    }
    let rest = bus
        .strip_prefix("unix:path=")
        .ok_or("DBUS_SESSION_BUS_ADDRESS must use unix:path=")?;
    let (path, extra) = match rest.split_once(',') {
        Some((p, opts)) => (p, Some(opts)),
        None => (rest, None),
    };
    if let Some(opts) = extra {
        let guid = opts
            .strip_prefix("guid=")
            .ok_or("unsupported DBUS_SESSION_BUS_ADDRESS option")?;
        if guid.is_empty() || !guid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid DBUS_SESSION_BUS_ADDRESS guid");
        }
    }
    if path.is_empty()
        || !path.starts_with('/')
        || path.ends_with('/')
        || path.contains("//")
        || path.bytes().any(|b| b < 0x20 || b == 0x7f)
        || Path::new(path)
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("invalid DBUS_SESSION_BUS_ADDRESS path");
    }
    Ok(path)
}

pub struct Session;
impl Session {
    pub fn validate(e: &SessionEnv) -> Result<Self, &'static str> {
        for (local, host) in [
            (&e.runtime, &e.host_runtime),
            (&e.display, &e.host_display),
            (&e.bus, &e.host_bus),
        ] {
            if local.is_empty() || host.is_empty() || local == host {
                return Err("expected a private runtime, display and D-Bus session");
            }
        }
        if e.host_ipc
            || !Path::new(&e.runtime).is_absolute()
            || (e.display.contains('/')
                && Path::new(&e.display).parent() != Some(Path::new(&e.runtime)))
            || !(e.display.starts_with("nested-")
                || Path::new(&e.display)
                    .file_name()
                    .is_some_and(|n| n.as_encoded_bytes().starts_with(b"wayland-")))
            || e.bus != format!("unix:path={}/bus", e.runtime)
            || e.bus.contains([',', '%'])
            || e.bus.contains(';')
        {
            return Err("unsafe test session environment");
        }
        Ok(Self)
    }

    pub fn validate_login(e: &LoginEnv) -> Result<Self, &'static str> {
        if e.wayland_socket {
            return Err("WAYLAND_SOCKET is not supported");
        }
        if e.runtime.is_empty()
            || !Path::new(&e.runtime).is_absolute()
            || e.runtime.contains('\0')
            || e.runtime.contains("//")
            || (e.runtime.len() > 1 && e.runtime.ends_with('/'))
        {
            return Err("invalid XDG_RUNTIME_DIR");
        }
        if e.display.is_empty()
            || e.display.contains('\0')
            || e.display.ends_with('/')
            || e.display.contains("//")
        {
            return Err("missing WAYLAND_DISPLAY");
        }
        if e.display.contains('/') {
            let p = Path::new(&e.display);
            if !p.is_absolute()
                || p.parent() != Some(Path::new(&e.runtime))
                || matches!(
                    p.file_name().and_then(|n| n.to_str()),
                    None | Some("" | "." | "..")
                )
            {
                return Err("WAYLAND_DISPLAY must live inside XDG_RUNTIME_DIR");
            }
        } else if matches!(e.display.as_str(), "." | "..") {
            return Err("invalid WAYLAND_DISPLAY");
        }
        let _ = parse_login_bus_path(&e.bus)?;
        match e.config_root.as_deref() {
            Some(root)
                if !root.is_empty() && Path::new(root).is_absolute() && !root.contains('\0') => {}
            _ => return Err("missing absolute XDG_CONFIG_HOME or HOME"),
        }
        Ok(Self)
    }

    pub fn preflight_runtime() -> Result<PathBuf, Box<dyn std::error::Error>> {
        let env = SessionEnv {
            runtime: env::var("XDG_RUNTIME_DIR")?,
            display: env::var("WAYLAND_DISPLAY")?,
            bus: env::var("DBUS_SESSION_BUS_ADDRESS")?,
            host_runtime: env::var("ZURA_HOST_RUNTIME")?,
            host_display: env::var("ZURA_HOST_DISPLAY")?,
            host_bus: env::var("ZURA_HOST_BUS")?,
            host_ipc: [
                "WAYLAND_SOCKET",
                "HYPRLAND_INSTANCE_SIGNATURE",
                "SWAYSOCK",
                "I3SOCK",
                "DISPLAY",
            ]
            .iter()
            .any(|key| env::var_os(key).is_some()),
        };
        Self::validate(&env)?;
        verify_private_dir(Path::new(&env.runtime))?;
        let host_meta = fs::symlink_metadata(&env.host_runtime)?;
        if !host_meta.file_type().is_dir() || host_meta.uid() != current_uid()? {
            return Err("unsafe host runtime directory".into());
        }
        let runtime = Path::new(&env.runtime).canonicalize()?;
        let display = runtime.join(&env.display);
        let host = Path::new(&env.host_runtime).canonicalize()?;
        for (key, child) in [("HOME", "home"), ("XDG_CONFIG_HOME", "config")] {
            if Path::new(&env::var(key)?).canonicalize()? != runtime.join(child) {
                return Err("expected private XDG directories".into());
            }
        }
        if runtime.parent() != Some(host.as_path())
            || !runtime
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"zura-test."))
            || !display.symlink_metadata()?.file_type().is_socket()
            || !runtime
                .join("bus")
                .symlink_metadata()?
                .file_type()
                .is_socket()
            || env.bus != format!("unix:path={}/bus", runtime.display())
            || runtime.join("bus").canonicalize()? != runtime.join("bus")
            || display.canonicalize()? != display
        {
            return Err("expected a private socket".into());
        }
        Ok(runtime)
    }

    pub fn preflight_login_runtime() -> Result<PathBuf, Box<dyn std::error::Error>> {
        let uid = current_uid()?;
        if uid == 0 {
            return Err("refusing to run login shell as root".into());
        }
        let config_root = env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|s| Path::new(s).is_absolute())
            .or_else(|| {
                env::var("HOME")
                    .ok()
                    .filter(|s| Path::new(s).is_absolute())
                    .map(|home| {
                        Path::new(&home)
                            .join(".config")
                            .to_string_lossy()
                            .into_owned()
                    })
            });
        let env = LoginEnv {
            runtime: env::var("XDG_RUNTIME_DIR")?,
            display: env::var("WAYLAND_DISPLAY")?,
            bus: env::var("DBUS_SESSION_BUS_ADDRESS")?,
            wayland_socket: env::var_os("WAYLAND_SOCKET").is_some(),
            config_root,
        };
        Self::validate_login(&env)?;
        verify_private_dir(Path::new(&env.runtime))?;
        let runtime = Path::new(&env.runtime).canonicalize()?;
        let display_name = Path::new(&env.display)
            .file_name()
            .ok_or("invalid WAYLAND_DISPLAY")?;
        let display = runtime.join(display_name);
        let meta = display.symlink_metadata()?;
        if !meta.file_type().is_socket()
            || meta.uid() != uid
            || (meta.mode() & 0o022) != 0
            || display.canonicalize()? != display
        {
            return Err("expected a user-owned Wayland socket inside XDG_RUNTIME_DIR".into());
        }
        let bus_path = Path::new(parse_login_bus_path(&env.bus)?);
        let bus_meta = bus_path.symlink_metadata()?;
        if !bus_meta.file_type().is_socket()
            || bus_meta.uid() != uid
            || bus_path.canonicalize()? != bus_path
        {
            return Err("expected a user-owned D-Bus session socket".into());
        }
        Ok(runtime)
    }

    pub fn preflight_runtime_for(mode: SessionMode) -> Result<PathBuf, Box<dyn std::error::Error>> {
        match mode {
            SessionMode::Isolated => Self::preflight_runtime(),
            SessionMode::Login => Self::preflight_login_runtime(),
        }
    }

    pub fn verify_wayland_protocols() -> Result<(), Box<dyn std::error::Error>> {
        let conn = Connection::connect_to_env()?;
        let (globals, _) = registry_queue_init::<Session>(&conn)?;
        for required in ["zwlr_layer_shell_v1", "wp_viewporter"] {
            if !globals
                .contents()
                .with_list(|l| l.iter().any(|g| g.interface == required))
            {
                return Err(format!("missing Wayland protocol {required}").into());
            }
        }
        Ok(())
    }

    pub fn preflight_for(mode: SessionMode) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let runtime = Self::preflight_runtime_for(mode)?;
        Self::verify_wayland_protocols()?;
        Ok(runtime)
    }

    pub fn preflight() -> Result<(), Box<dyn std::error::Error>> {
        Self::preflight_for(SessionMode::Isolated).map(|_| ())
    }
}
impl Dispatch<wl_registry::WlRegistry, wayland_client::globals::GlobalListContents> for Session {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &wayland_client::globals::GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

pub fn termination_signal() -> impl iced::futures::Stream<Item = ()> {
    iced::futures::stream::once(async {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        let mut sigint =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).ok();
        match (sigterm.as_mut(), sigint.as_mut()) {
            (Some(term), Some(int)) => {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = int.recv() => {}
                }
            }
            (Some(term), None) => {
                term.recv().await;
            }
            (None, Some(int)) => {
                int.recv().await;
            }
            (None, None) => eprintln!("signal setup: failed to install SIGTERM/SIGINT handlers"),
        }
    })
}

pub fn reload_signals() -> impl iced::futures::Stream<Item = ()> {
    use iced::futures::SinkExt;
    iced::stream::channel(1, async |mut out| {
        let mut signals =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("reload unavailable: {e}");
                    return;
                }
            };
        while signals.recv().await.is_some() {
            if out.send(()).await.is_err() {
                return;
            }
        }
    })
}
