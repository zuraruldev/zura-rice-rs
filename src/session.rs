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

pub struct SessionEnv {
    pub runtime: String,
    pub display: String,
    pub bus: String,
    pub host_runtime: String,
    pub host_display: String,
    pub host_bus: String,
    pub host_ipc: bool,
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
    pub fn preflight() -> Result<(), Box<dyn std::error::Error>> {
        let _runtime = Self::preflight_runtime()?;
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
