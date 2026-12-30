use crate::{config::Config, session::current_uid};
use rustix::{
    fs::{self, AtFlags, CWD, Mode, OFlags, ResolveFlags},
    io::Errno,
};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::File,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

const FILE_NAME: &str = "preferences.toml";
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Overrides {
    wallpaper: Option<PathBuf>,
    show_audio_toggle: Option<bool>,
    show_game_mode_toggle: Option<bool>,
}

impl Overrides {
    fn apply(&self, base: Config) -> Result<Config, String> {
        let wallpaper = match self.wallpaper.as_deref() {
            None => base.wallpaper,
            Some(path) if path == Path::new("black") => None,
            Some(path)
                if path.is_absolute() && !path.as_os_str().as_encoded_bytes().contains(&0) =>
            {
                Some(path.to_owned())
            }
            Some(_) => {
                return Err("preferences: expected an absolute wallpaper path or black".into());
            }
        };
        Ok(Config {
            wallpaper,
            show_audio_toggle: self.show_audio_toggle.unwrap_or(base.show_audio_toggle),
            show_game_mode_toggle: self
                .show_game_mode_toggle
                .unwrap_or(base.show_game_mode_toggle),
            ..base
        })
    }

    fn update(self, previous: &Config, next: &Config) -> Self {
        Self {
            wallpaper: if previous.wallpaper == next.wallpaper {
                self.wallpaper
            } else {
                Some(next.wallpaper.clone().unwrap_or_else(|| "black".into()))
            },
            show_audio_toggle: if previous.show_audio_toggle == next.show_audio_toggle {
                self.show_audio_toggle
            } else {
                Some(next.show_audio_toggle)
            },
            show_game_mode_toggle: if previous.show_game_mode_toggle == next.show_game_mode_toggle {
                self.show_game_mode_toggle
            } else {
                Some(next.show_game_mode_toggle)
            },
        }
    }
}

fn storage_error(error: impl std::fmt::Display) -> String {
    format!("preferences: {error}")
}

fn directory(path: &Path) -> Result<File, Errno> {
    fs::openat2(
        CWD,
        path,
        OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )
    .map(File::from)
}

fn config_dir(create: bool) -> Result<Option<File>, String> {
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
    let app = root.join("zura-rice-rs");
    let mut result = None;
    for path in [&root, &app] {
        let dir = match directory(path) {
            Ok(dir) => dir,
            Err(Errno::NOENT) if !create => return Ok(None),
            Err(Errno::NOENT) => {
                let parent = directory(path.parent().ok_or("invalid config path")?)
                    .map_err(storage_error)?;
                let name = path.file_name().ok_or("invalid config path")?;
                match fs::mkdirat(&parent, name, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => (),
                    Err(e) => return Err(storage_error(e)),
                }
                directory(path).map_err(storage_error)?
            }
            Err(e) => return Err(storage_error(e)),
        };
        let meta = dir.metadata().map_err(storage_error)?;
        if meta.uid() != current_uid()? || meta.mode() & 0o022 != 0 {
            return Err("unsafe preferences directory".into());
        }
        result = Some(dir);
    }
    Ok(result)
}

fn read_overrides(dir: &File) -> Result<Overrides, String> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = match fs::openat(dir, FILE_NAME, flags, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(Errno::NOENT) => return Ok(Overrides::default()),
        Err(e) => return Err(storage_error(e)),
    };
    let meta = file.metadata().map_err(storage_error)?;
    if !meta.is_file()
        || meta.nlink() != 1
        || meta.uid() != current_uid()?
        || meta.mode() & 0o077 != 0
    {
        return Err("preferences must be a private regular file owned by the current user".into());
    }
    let mut data = String::new();
    file.take(MAX_BYTES + 1)
        .read_to_string(&mut data)
        .map_err(storage_error)?;
    if data.len() as u64 > MAX_BYTES {
        return Err("preferences exceed 64 KiB".into());
    }
    toml::from_str(&data).map_err(|_| "invalid preferences".into())
}

pub fn startup_config() -> Result<Config, String> {
    let base = Config::read()?;
    Ok(with_overrides(base.clone()).unwrap_or_else(|error| {
        eprintln!("Ignoring UI preferences: {error}");
        base
    }))
}

pub fn read_config() -> Result<Config, String> {
    with_overrides(Config::read()?)
}

fn with_overrides(base: Config) -> Result<Config, String> {
    match config_dir(false)? {
        None => Ok(base),
        Some(dir) => read_overrides(&dir)?.apply(base),
    }
}

pub fn save(previous: &Config, next: &Config) -> Result<(), String> {
    const STALE: &str = "configuration changed on disk";
    if previous == next {
        return if read_config()? == *previous {
            Ok(())
        } else {
            Err(STALE.into())
        };
    }
    let dir = config_dir(true)?.ok_or("missing preferences directory")?;
    dir.try_lock().map_err(storage_error)?;
    let overrides = read_overrides(&dir)?;
    let base = Config::read()?;
    if overrides.apply(base.clone())? != *previous {
        return Err(STALE.into());
    }
    let updated = overrides.update(previous, next);
    if updated.apply(base)? != *next {
        return Err("only wallpaper and sidebar preferences can be changed".into());
    }
    let data = toml::to_string(&updated).map_err(|_| "invalid preferences")?;
    if data.len() as u64 > MAX_BYTES {
        return Err("preferences exceed 64 KiB".into());
    }
    replace(&dir, data.as_bytes())
}

fn replace(dir: &File, data: &[u8]) -> Result<(), String> {
    let tmp = format!(".preferences.{}.tmp", std::process::id());
    let flags = OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC;
    let fd =
        fs::openat(dir, tmp.as_str(), flags, Mode::RUSR | Mode::WUSR).map_err(storage_error)?;
    let mut file = File::from(fd);
    let result = file
        .write_all(data)
        .and_then(|()| file.sync_all())
        .map_err(storage_error)
        .and_then(|()| fs::renameat(dir, tmp.as_str(), dir, FILE_NAME).map_err(storage_error));
    if result.is_err() {
        if let Err(error) = fs::unlinkat(dir, tmp.as_str(), AtFlags::empty()) {
            eprintln!("preferences: temporary file cleanup: {error}");
        }
    } else if let Err(error) = dir.sync_all() {
        // The rename is already visible, so keep the UI consistent with disk.
        eprintln!("preferences: directory sync failed: {error}");
    }
    result
}

const MAX_ENTRIES: usize = 4096;
const MAX_CHOICES: usize = 256;

pub fn choices() -> Result<Vec<PathBuf>, String> {
    let folder = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("missing home directory")?
        .join("Pictures/Wallpapers");
    let mut files = match directory(&folder) {
        Ok(dir) => scan(&dir, &folder)?,
        Err(Errno::NOENT) => Vec::new(),
        Err(error) => return Err(storage_error(error)),
    };
    if let Some(base) = Config::read()?.wallpaper
        && !files.contains(&base)
    {
        files.push(base);
    }
    Ok(files)
}

fn scan(dir: &File, folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let entries = fs::Dir::read_from(dir).map_err(storage_error)?;
    for entry in entries.take(MAX_ENTRIES) {
        let entry = entry.map_err(storage_error)?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        let Some(ext) = name.rsplit_once('.').map(|(_, ext)| ext) else {
            continue;
        };
        if !["png", "jpg", "jpeg"]
            .iter()
            .any(|image| ext.eq_ignore_ascii_case(image))
            || name.chars().any(char::is_control)
        {
            continue;
        }
        match fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) if fs::FileType::from_raw_mode(stat.st_mode) == fs::FileType::RegularFile => {
                files.push(folder.join(name))
            }
            Ok(_) | Err(Errno::NOENT) => (),
            Err(e) => return Err(storage_error(e)),
        }
    }
    files.sort_unstable();
    files.truncate(MAX_CHOICES);
    Ok(files)
}
