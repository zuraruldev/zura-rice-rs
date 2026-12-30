use crate::session::current_uid;
use serde::Deserialize;
use std::{
    env, fs,
    io::{self, Read},
    os::unix::{fs::MetadataExt, fs::OpenOptionsExt},
    path::PathBuf,
};

const MAX_CONFIG_BYTES: usize = 64 * 1024;
const MAX_COMMAND_ARGS: usize = 64;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub wallpaper: Option<PathBuf>,
    pub clock_position: (u32, u32),
    pub emoji_file: Option<PathBuf>,
    pub snip_command: Option<Vec<String>>,
    pub color_picker_command: Option<Vec<String>>,
    pub inhibit_command: Option<Vec<String>>,
    pub lock_command: Option<Vec<String>>,
    pub logout_command: Option<Vec<String>>,
    pub suspend_command: Option<Vec<String>>,
    pub reboot_command: Option<Vec<String>>,
    pub shutdown_command: Option<Vec<String>>,
    pub show_audio_toggle: bool,
    pub show_game_mode_toggle: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            wallpaper: None,
            clock_position: (312, 504),
            emoji_file: None,
            snip_command: None,
            color_picker_command: None,
            inhibit_command: None,
            lock_command: None,
            logout_command: None,
            suspend_command: None,
            reboot_command: None,
            shutdown_command: None,
            show_audio_toggle: false,
            show_game_mode_toggle: false,
        }
    }
}
impl Config {
    pub fn parse(data: &str) -> Result<Self, String> {
        if data.len() > MAX_CONFIG_BYTES {
            return Err("configuration exceeds 64 KiB".into());
        }
        let cfg: Self = toml::from_str(data).map_err(|error| {
            let line = error
                .span()
                .and_then(|span| data.get(..span.start))
                .map(|prefix| prefix.bytes().filter(|b| *b == b'\n').count())
                .unwrap_or(0);
            let field = match data
                .lines()
                .nth(line)
                .and_then(|s| s.split_once('=').map(|(k, _)| k.trim()))
            {
                Some("wallpaper") => "wallpaper",
                Some("clock_position") => "clock_position",
                Some("emoji_file") => "emoji_file",
                Some("snip_command") => "snip_command",
                Some("color_picker_command") => "color_picker_command",
                Some("inhibit_command") => "inhibit_command",
                Some("lock_command") => "lock_command",
                Some("logout_command") => "logout_command",
                Some("suspend_command") => "suspend_command",
                Some("reboot_command") => "reboot_command",
                Some("shutdown_command") => "shutdown_command",
                Some("show_audio_toggle") => "show_audio_toggle",
                Some("show_game_mode_toggle") => "show_game_mode_toggle",
                _ => "configuration",
            };
            format!("invalid {field} on line {}", line + 1)
        })?;
        for (name, path) in [
            ("wallpaper", &cfg.wallpaper),
            ("emoji_file", &cfg.emoji_file),
        ] {
            if let Some(p) = path
                && (!p.is_absolute() || p.as_os_str().as_encoded_bytes().contains(&0))
            {
                return Err(format!("{name}: expected absolute path"));
            }
        }
        for (name, cmd) in [
            ("snip_command", &cfg.snip_command),
            ("color_picker_command", &cfg.color_picker_command),
            ("inhibit_command", &cfg.inhibit_command),
            ("lock_command", &cfg.lock_command),
            ("logout_command", &cfg.logout_command),
            ("suspend_command", &cfg.suspend_command),
            ("reboot_command", &cfg.reboot_command),
            ("shutdown_command", &cfg.shutdown_command),
        ] {
            if let Some(argv) = cmd {
                validate_command_argv(name, argv)?;
            }
        }
        Ok(cfg)
    }
    pub fn read() -> Result<Self, String> {
        let root = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(".config"))
            })
            .ok_or("missing XDG config root")?;
        let app_dir = root.join("zura-rice-rs");
        let uid = current_uid()?;
        match fs::symlink_metadata(&app_dir) {
            Ok(dir_meta) => {
                if !dir_meta.file_type().is_dir()
                    || dir_meta.uid() != uid
                    || (dir_meta.mode() & 0o022) != 0
                {
                    return Err(
                        "configuration directory must be owned by current user and not writable by others"
                            .into(),
                    );
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("configuration directory: {e}")),
        }
        let path = app_dir.join("config.toml");
        let flags = (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32;
        let file = match fs::OpenOptions::new()
            .read(true)
            .custom_flags(flags)
            .open(&path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("configuration: {e}")),
        };
        let meta = file.metadata().map_err(|e| format!("configuration: {e}"))?;
        if !meta.is_file() || meta.nlink() != 1 || meta.len() > MAX_CONFIG_BYTES as u64 {
            return Err("configuration must be a regular file up to 64 KiB".into());
        }
        if meta.uid() != uid || (meta.mode() & 0o022) != 0 {
            return Err(
                "configuration must be owned by current user and not writable by others".into(),
            );
        }
        let mut data = String::new();
        file.take(MAX_CONFIG_BYTES as u64 + 1)
            .read_to_string(&mut data)
            .map_err(|e| format!("configuration: {e}"))?;
        Self::parse(&data)
    }
}

fn validate_command_argv(name: &str, argv: &[String]) -> Result<(), String> {
    if argv.is_empty() || argv.len() > MAX_COMMAND_ARGS {
        return Err(format!("{name}: expected 1..={MAX_COMMAND_ARGS} arguments"));
    }
    if argv.iter().any(|arg| arg.contains('\0')) {
        return Err(format!("{name}: NUL byte not allowed"));
    }
    let prog = &argv[0];
    if prog.is_empty()
        || prog.trim() != prog
        || matches!(prog.as_str(), "." | "..")
        || prog.ends_with('/')
        || prog.bytes().any(|b| b < 0x20 || b == 0x7f)
        || std::path::Path::new(prog)
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!("{name}: invalid executable name"));
    }
    if prog.contains('/') && !prog.starts_with('/') {
        return Err(format!(
            "{name}: executable path must be absolute or a bare name"
        ));
    }
    Ok(())
}
