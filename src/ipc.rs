use crate::session::{current_uid, verify_private_dir};
use iced::{
    futures::{SinkExt, Stream},
    stream,
};
use std::{
    fs::{self, Permissions},
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{Semaphore, oneshot},
    time::timeout,
};

pub const SOCKET_NAME: &str = "zura-rice-rs.sock";
const LOCK_NAME: &str = "zura-rice-rs.lock";
pub const MAX_LINE_BYTES: usize = 512;
const IO_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_TIMEOUT: Duration = Duration::from_millis(250);
const MAX_CONCURRENT_CLIENTS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Launcher,
    Clipboard,
    Emoji,
    Settings,
    Session,
    SidebarLeft,
    SidebarRight,
    ToggleDnd,
    Close,
    Snip,
    ColorPicker,
    OsdVolume { percent: u8, muted: bool },
    OsdBrightness { percent: u8 },
    VolumeStep(i8),
    VolumeMute,
    BrightnessStep(i8),
    DismissNotification(u32),
    ClearNotifications,
    Status,
}

impl Command {
    pub fn parse(line: &str) -> Result<Self, String> {
        let stripped = line
            .strip_suffix('\n')
            .unwrap_or(line)
            .strip_suffix('\r')
            .unwrap_or_else(|| line.strip_suffix('\n').unwrap_or(line));
        if stripped.is_empty() || stripped.len() > MAX_LINE_BYTES || stripped.contains(['\n', '\r'])
        {
            return Err("invalid ipc command".into());
        }
        let tokens: Vec<&str> = stripped.split_whitespace().collect();
        Self::from_args(&tokens)
    }

    pub fn from_args<S: AsRef<str>>(args: &[S]) -> Result<Self, String> {
        let parts: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
        match parts.as_slice() {
            ["launcher"] => Ok(Self::Launcher),
            ["clipboard"] => Ok(Self::Clipboard),
            ["emoji"] => Ok(Self::Emoji),
            ["settings"] => Ok(Self::Settings),
            ["session"] => Ok(Self::Session),
            ["sidebar-left"] => Ok(Self::SidebarLeft),
            ["sidebar-right"] => Ok(Self::SidebarRight),
            ["dnd"] => Ok(Self::ToggleDnd),
            ["close"] => Ok(Self::Close),
            ["snip"] => Ok(Self::Snip),
            ["color-picker"] => Ok(Self::ColorPicker),
            ["volume-up"] => Ok(Self::VolumeStep(5)),
            ["volume-down"] => Ok(Self::VolumeStep(-5)),
            ["volume-mute"] => Ok(Self::VolumeMute),
            ["brightness-up"] => Ok(Self::BrightnessStep(5)),
            ["brightness-down"] => Ok(Self::BrightnessStep(-5)),
            ["clear-notifications"] => Ok(Self::ClearNotifications),
            ["status"] => Ok(Self::Status),
            ["osd", "volume", pct] => parse_volume(pct, false),
            ["osd", "volume", pct, "muted"] => parse_volume(pct, true),
            ["osd", "brightness", pct] => parse_brightness(pct),
            ["dismiss-notification", id] => {
                if !is_ascii_digits(id) {
                    return Err("invalid notification id".into());
                }
                let parsed: u32 = id.parse().map_err(|_| "invalid notification id")?;
                if parsed == 0 {
                    return Err("notification id must be non-zero".into());
                }
                Ok(Self::DismissNotification(parsed))
            }
            _ => Err("unknown ipc command".into()),
        }
    }

    pub fn to_wire(&self) -> String {
        match self {
            Self::Launcher => "launcher".into(),
            Self::Clipboard => "clipboard".into(),
            Self::Emoji => "emoji".into(),
            Self::Settings => "settings".into(),
            Self::Session => "session".into(),
            Self::SidebarLeft => "sidebar-left".into(),
            Self::SidebarRight => "sidebar-right".into(),
            Self::ToggleDnd => "dnd".into(),
            Self::Close => "close".into(),
            Self::Snip => "snip".into(),
            Self::ColorPicker => "color-picker".into(),
            Self::OsdVolume {
                percent,
                muted: false,
            } => format!("osd volume {percent}"),
            Self::OsdVolume {
                percent,
                muted: true,
            } => format!("osd volume {percent} muted"),
            Self::OsdBrightness { percent } => format!("osd brightness {percent}"),
            Self::VolumeStep(delta) if *delta >= 0 => "volume-up".into(),
            Self::VolumeStep(_) => "volume-down".into(),
            Self::VolumeMute => "volume-mute".into(),
            Self::BrightnessStep(delta) if *delta >= 0 => "brightness-up".into(),
            Self::BrightnessStep(_) => "brightness-down".into(),
            Self::DismissNotification(id) => format!("dismiss-notification {id}"),
            Self::ClearNotifications => "clear-notifications".into(),
            Self::Status => "status".into(),
        }
    }
}

fn is_ascii_digits(raw: &str) -> bool {
    !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit())
}

fn parse_volume(raw: &str, muted: bool) -> Result<Command, String> {
    if !is_ascii_digits(raw) {
        return Err("invalid volume percent".into());
    }
    let percent: u8 = raw.parse().map_err(|_| "invalid volume percent")?;
    if percent > 150 {
        return Err("volume percent exceeds 150".into());
    }
    Ok(Command::OsdVolume { percent, muted })
}

fn parse_brightness(raw: &str) -> Result<Command, String> {
    if !is_ascii_digits(raw) {
        return Err("invalid brightness percent".into());
    }
    let percent: u8 = raw.parse().map_err(|_| "invalid brightness percent")?;
    if percent > 100 {
        return Err("brightness percent exceeds 100".into());
    }
    Ok(Command::OsdBrightness { percent })
}

pub fn socket_path(runtime: &Path) -> PathBuf {
    runtime.join(SOCKET_NAME)
}

/// Exclusive per-runtime single-instance lock held for the daemon's lifetime.
#[derive(Debug)]
pub struct InstanceLock {
    _file: fs::File,
}

/// Acquires an exclusive non-blocking `flock` inside a verified private `0700` runtime directory.
pub fn acquire_instance_lock(runtime: &Path) -> Result<InstanceLock, String> {
    verify_private_dir(runtime)?;
    let uid = current_uid()?;
    let lock_path = runtime.join(LOCK_NAME);
    let flags = rustix::fs::OFlags::CREATE
        | rustix::fs::OFlags::WRONLY
        | rustix::fs::OFlags::CLOEXEC
        | rustix::fs::OFlags::NOCTTY;
    let fd = rustix::fs::openat2(
        rustix::fs::CWD,
        &lock_path,
        flags,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        rustix::fs::ResolveFlags::NO_SYMLINKS,
    )
    .map_err(|e| format!("instance lock open failed: {e}"))?;
    let file = fs::File::from(fd);
    let meta = file
        .metadata()
        .map_err(|e| format!("instance lock stat failed: {e}"))?;
    if !meta.is_file() || meta.nlink() != 1 || meta.uid() != uid || (meta.mode() & 0o077) != 0 {
        return Err("unsafe instance lock file".into());
    }
    match file.try_lock() {
        Ok(()) => Ok(InstanceLock { _file: file }),
        Err(fs::TryLockError::WouldBlock) => {
            Err("another zura-rice-rs instance is already running".into())
        }
        Err(fs::TryLockError::Error(e)) => Err(format!("instance lock failed: {e}")),
    }
}

#[derive(Clone)]
pub struct Responder(Arc<Mutex<Option<oneshot::Sender<String>>>>);

impl std::fmt::Debug for Responder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Responder")
    }
}

impl Responder {
    pub fn from_sender(tx: oneshot::Sender<String>) -> Self {
        Self(Arc::new(Mutex::new(Some(tx))))
    }

    pub fn respond(&self, message: impl Into<String>) {
        if let Ok(mut slot) = self.0.lock()
            && let Some(tx) = slot.take()
        {
            let _ = tx.send(message.into());
        }
    }
}

#[derive(Debug, Clone)]
pub struct IpcRequest {
    pub command: Command,
    pub responder: Responder,
}

fn verify_socket_file(path: &Path) -> Result<(), String> {
    let parent = path.parent().ok_or("invalid ipc socket path")?;
    verify_private_dir(parent)?;
    let meta = fs::symlink_metadata(path).map_err(|e| format!("ipc socket unavailable: {e}"))?;
    let uid = current_uid()?;
    if !meta.file_type().is_socket() || meta.uid() != uid || (meta.mode() & 0o077) != 0 {
        return Err("unsafe ipc socket permissions or type".into());
    }
    Ok(())
}

pub async fn send(path: &Path, command: &Command) -> Result<String, String> {
    verify_socket_file(path)?;
    let mut stream = timeout(IO_TIMEOUT, UnixStream::connect(path))
        .await
        .map_err(|_| "ipc connect timed out")?
        .map_err(|e| format!("ipc connect failed: {e}"))?;
    let wire = format!("{}\n", command.to_wire());
    timeout(IO_TIMEOUT, stream.write_all(wire.as_bytes()))
        .await
        .map_err(|_| "ipc write timed out")?
        .map_err(|e| format!("ipc write failed: {e}"))?;
    let mut reader = BufReader::new(stream.take((MAX_LINE_BYTES * 4) as u64));
    let mut reply = String::new();
    let n = timeout(IO_TIMEOUT, reader.read_line(&mut reply))
        .await
        .map_err(|_| "ipc read timed out")?
        .map_err(|e| format!("ipc read failed: {e}"))?;
    if n == 0 {
        return Err("ipc closed without reply".into());
    }
    Ok(reply.trim_end_matches(['\r', '\n']).to_string())
}

#[allow(clippy::ptr_arg)]
pub fn listen(path: &PathBuf) -> impl Stream<Item = IpcRequest> + use<> {
    let path = path.clone();
    stream::channel(16, move |out| async move {
        if let Err(err) = serve_socket(path, out).await {
            eprintln!("ipc: {err}");
        }
    })
}

struct SocketGuard {
    path: PathBuf,
    dev: u64,
    ino: u64,
}

impl Drop for SocketGuard {
    fn drop(&mut self) {
        if let Ok(meta) = fs::symlink_metadata(&self.path)
            && meta.dev() == self.dev
            && meta.ino() == self.ino
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub async fn bind_socket(path: &Path) -> Result<(UnixListener, u64, u64), String> {
    let parent = path.parent().ok_or("invalid ipc socket path")?;
    verify_private_dir(parent)?;
    let uid = current_uid()?;

    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.file_type().is_socket() || meta.uid() != uid {
            return Err("refusing to replace non-socket or foreign file".into());
        }
        match timeout(PROBE_TIMEOUT, UnixStream::connect(path)).await {
            Ok(Ok(_)) => return Err("ipc socket already active".into()),
            Ok(Err(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                ) =>
            {
                fs::remove_file(path).map_err(|e| format!("stale socket cleanup failed: {e}"))?;
            }
            _ => return Err("ipc socket busy or unresponsive".into()),
        }
    }

    let listener = UnixListener::bind(path).map_err(|e| format!("bind failed: {e}"))?;
    let meta = match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_socket() && m.uid() == uid => m,
        _ => {
            let _ = fs::remove_file(path);
            return Err("bound ipc socket verification failed".into());
        }
    };
    if let Err(e) = fs::set_permissions(path, Permissions::from_mode(0o600)) {
        let _ = fs::remove_file(path);
        return Err(format!("chmod failed: {e}"));
    }
    Ok((listener, meta.dev(), meta.ino()))
}

async fn serve_socket(
    path: PathBuf,
    out: iced::futures::channel::mpsc::Sender<IpcRequest>,
) -> Result<(), String> {
    let uid = current_uid()?;
    let (listener, dev, ino) = bind_socket(&path).await?;
    let _guard = SocketGuard { path, dev, ino };
    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_CLIENTS));
    loop {
        let (mut stream, _) = match listener.accept().await {
            Ok(pair) => pair,
            Err(err) => {
                eprintln!("ipc accept: {err}");
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let Ok(cred) = stream.peer_cred() else {
            continue;
        };
        if cred.uid() != uid {
            continue;
        }
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            tokio::spawn(async move {
                let _ = timeout(Duration::from_millis(200), stream.write_all(b"err: busy\n")).await;
            });
            continue;
        };
        let mut tx = out.clone();
        tokio::spawn(async move {
            let _permit = permit;
            handle_client(stream, &mut tx).await;
        });
    }
}

async fn handle_client(
    mut stream: UnixStream,
    out: &mut iced::futures::channel::mpsc::Sender<IpcRequest>,
) {
    let (read_half, mut write_half) = stream.split();
    let max_read = MAX_LINE_BYTES + 2;
    let mut reader = BufReader::new(read_half.take(max_read as u64));
    let mut line = String::new();
    let read_res = timeout(IO_TIMEOUT, reader.read_line(&mut line)).await;
    let reply = match read_res {
        Ok(Ok(0)) => return,
        Ok(Ok(_)) => {
            let too_long = (line.len() == max_read && !line.ends_with('\n'))
                || line.trim_end_matches(['\r', '\n']).len() > MAX_LINE_BYTES;
            if too_long {
                "err: command too long".into()
            } else {
                match Command::parse(&line) {
                    Ok(command) => {
                        let (reply_tx, reply_rx) = oneshot::channel();
                        let req = IpcRequest {
                            command,
                            responder: Responder(Arc::new(Mutex::new(Some(reply_tx)))),
                        };
                        match timeout(IO_TIMEOUT, out.send(req)).await {
                            Ok(Ok(())) => timeout(IO_TIMEOUT, reply_rx)
                                .await
                                .ok()
                                .and_then(Result::ok)
                                .unwrap_or_else(|| "err: response timeout".into()),
                            Ok(Err(_)) => "err: shutting down".into(),
                            Err(_) => "err: daemon busy".into(),
                        }
                    }
                    Err(err) => format!("err: {err}"),
                }
            }
        }
        Ok(Err(_)) => "err: invalid input".into(),
        Err(_) => "err: read timeout".into(),
    };
    let clean = reply.replace(['\r', '\n'], " ");
    let _ = timeout(
        IO_TIMEOUT,
        write_half.write_all(format!("{clean}\n").as_bytes()),
    )
    .await;
}
