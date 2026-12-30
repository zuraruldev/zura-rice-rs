use serde::Deserialize;
use std::io::Read;
const MAX_CONFIG_BYTES: usize = 64 * 1024;
use std::{env, fs, io, path::PathBuf};
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub wallpaper: Option<PathBuf>,
    pub clock_position: (u32, u32),
}
impl Default for Config {
    fn default() -> Self {
        Self {
            wallpaper: None,
            clock_position: (312, 504),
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
                _ => "configuration",
            };
            format!("invalid {field} on line {}", line + 1)
        })?;
        if cfg
            .wallpaper
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
        {
            return Err("wallpaper: expected absolute path".into());
        }
        Ok(cfg)
    }
    pub fn read() -> Result<Self, String> {
        let root = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .ok_or("missing XDG config root")?;
        let path = root.join("zura-rice-rs/config.toml");
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("configuration: {e}")),
        };
        if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES as u64 {
            return Err("configuration must be a regular file up to 64 KiB".into());
        }
        let file = fs::File::open(path).map_err(|e| format!("configuration: {e}"))?;
        let mut data = String::new();
        file.take(MAX_CONFIG_BYTES as u64 + 1)
            .read_to_string(&mut data)
            .map_err(|e| format!("configuration: {e}"))?;
        Self::parse(&data)
    }
}
