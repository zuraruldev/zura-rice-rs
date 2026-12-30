use crate::search::model::AppEntry;
use std::{
    collections::HashSet,
    env, fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::process::Command;

const MAX_DESKTOP_BYTES: u64 = 64 * 1024;
const MAX_APPS: usize = 1024;
const MAX_SCANNED_ENTRIES: usize = 4096;

fn is_field_code(ch: char) -> bool {
    matches!(
        ch,
        'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'c' | 'k' | 'v' | 'm'
    )
}

pub fn parse_exec(exec: &str) -> Result<Vec<String>, String> {
    if exec.contains('\0') {
        return Err("NUL byte in Exec".into());
    }
    let mut raw_tokens: Vec<(Vec<(char, bool)>, bool)> = Vec::new();
    let mut current: Vec<(char, bool)> = Vec::new();
    let mut chars = exec.chars().peekable();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    let mut saw_quote = false;

    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), ch) if ch == q => quote = None,
            (Some('"'), '\\') => {
                let next = chars.next().ok_or("dangling escape in Exec")?;
                if matches!(next, '"' | '`' | '$' | '\\') {
                    current.push((next, true));
                } else {
                    current.push(('\\', true));
                    current.push((next, true));
                }
            }
            (Some(_), ch) => current.push((ch, true)),
            (None, '"') | (None, '\'') => {
                quote = Some(c);
                in_token = true;
                saw_quote = true;
            }
            (None, '\\') => {
                let next = chars.next().ok_or("dangling escape in Exec")?;
                current.push((next, true));
                in_token = true;
            }
            (None, ch) if ch.is_whitespace() => {
                if in_token {
                    raw_tokens.push((std::mem::take(&mut current), saw_quote));
                    in_token = false;
                    saw_quote = false;
                }
            }
            (None, ch) => {
                current.push((ch, false));
                in_token = true;
            }
        }
    }
    if quote.is_some() {
        return Err("unterminated quote in Exec".into());
    }
    if in_token {
        raw_tokens.push((current, saw_quote));
    }
    if raw_tokens.is_empty() {
        return Err("empty Exec command".into());
    }

    let mut args = Vec::with_capacity(raw_tokens.len());
    for (idx, (token, was_quoted)) in raw_tokens.into_iter().enumerate() {
        let mut expanded = String::with_capacity(token.len());
        let mut stripped_field_code = false;
        let mut i = 0;
        while i < token.len() {
            let (ch, quoted) = token[i];
            if ch == '%'
                && !quoted
                && let Some(&(next_ch, next_quoted)) = token.get(i + 1)
                && !next_quoted
            {
                if next_ch == '%' {
                    expanded.push('%');
                    i += 2;
                    continue;
                }
                if is_field_code(next_ch) {
                    stripped_field_code = true;
                    i += 2;
                    continue;
                }
            }
            expanded.push(ch);
            i += 1;
        }
        if idx == 0 {
            if stripped_field_code || expanded.is_empty() || expanded.starts_with('-') {
                return Err("invalid Exec program".into());
            }
            args.push(expanded);
        } else if !expanded.is_empty() || (was_quoted && !stripped_field_code) {
            args.push(expanded);
        }
    }
    Ok(args)
}

fn try_exec_exists(program: &str) -> bool {
    if program.is_empty() || program.contains('\0') {
        return false;
    }
    let check_exec =
        |p: &Path| fs::metadata(p).is_ok_and(|m| m.is_file() && (m.mode() & 0o111) != 0);
    let p = Path::new(program);
    if p.is_absolute() {
        return check_exec(p);
    }
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| check_exec(&dir.join(program)))
}

fn unescape_desktop_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn parse_desktop_entry(id: &str, content: &str) -> Option<AppEntry> {
    let mut in_section = false;
    let mut entry_type = None;
    let mut name = None;
    let mut generic_name = String::new();
    let mut exec_raw = None;
    let mut try_exec = None;
    let mut work_dir_raw = None;
    let mut keywords = String::new();
    let mut terminal = false;
    let mut hidden = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line == "[Desktop Entry]";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Type" => entry_type = Some(value),
            "Name" => name = Some(unescape_desktop_string(value)),
            "GenericName" => generic_name = unescape_desktop_string(value),
            "Exec" => exec_raw = Some(unescape_desktop_string(value)),
            "TryExec" => try_exec = Some(unescape_desktop_string(value)),
            "Path" => work_dir_raw = Some(unescape_desktop_string(value)),
            "Keywords" => keywords = unescape_desktop_string(value).replace(';', " "),
            "Terminal" => terminal = value.eq_ignore_ascii_case("true"),
            "NoDisplay" | "Hidden" if value.eq_ignore_ascii_case("true") => hidden = true,
            _ => {}
        }
    }

    if hidden || entry_type != Some("Application") {
        return None;
    }
    if let Some(te) = try_exec
        && !try_exec_exists(&te)
    {
        return None;
    }
    let name: String = name?.trim().chars().take(128).collect();
    if name.is_empty() {
        return None;
    }
    let exec = parse_exec(&exec_raw?).ok()?;
    let work_dir = work_dir_raw.map(PathBuf::from).filter(|p| {
        p.is_absolute() && !p.as_os_str().as_encoded_bytes().contains(&0) && p.is_dir()
    });
    Some(AppEntry {
        id: id.to_string(),
        name,
        generic_name: generic_name.chars().take(128).collect(),
        exec,
        terminal,
        keywords: keywords.chars().take(256).collect(),
        work_dir,
    })
}

pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(data_home) = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        dirs.push(data_home.join("applications"));
    } else if let Some(home) = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        dirs.push(home.join(".local/share/applications"));
    }
    let data_dirs = env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/share".into());
    for dir in env::split_paths(&data_dirs) {
        if dir.is_absolute() {
            dirs.push(dir.join("applications"));
        }
    }
    dirs
}

pub fn scan_applications() -> Vec<AppEntry> {
    scan_applications_in(&application_dirs())
}

pub fn scan_applications_in(dirs: &[PathBuf]) -> Vec<AppEntry> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    let mut scanned = 0usize;
    for dir in dirs {
        let Ok(read_dir) = fs::read_dir(dir) else {
            continue;
        };
        for entry in read_dir.flatten() {
            if apps.len() >= MAX_APPS || scanned >= MAX_SCANNED_ENTRIES {
                break;
            }
            scanned += 1;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(id) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !seen.insert(id.to_string()) {
                continue;
            }
            if let Some(content) = read_bounded(&path)
                && let Some(app) = parse_desktop_entry(id, &content)
            {
                apps.push(app);
            }
        }
    }
    apps.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    apps
}

fn read_bounded(path: &Path) -> Option<String> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_DESKTOP_BYTES {
        return None;
    }
    let mut out = String::new();
    file.take(MAX_DESKTOP_BYTES + 1)
        .read_to_string(&mut out)
        .ok()?;
    if out.len() as u64 > MAX_DESKTOP_BYTES {
        return None;
    }
    Some(out)
}

pub async fn launch(entry: AppEntry) -> Result<(), String> {
    let (program, args) = entry.exec.split_first().ok_or("empty desktop exec")?;
    if program.starts_with('-') || program.contains('\0') {
        return Err("invalid desktop exec program".into());
    }
    let mut cmd = if entry.terminal {
        let mut c = Command::new("kitty");
        c.arg("-e").arg(program).args(args);
        c
    } else {
        let mut c = Command::new(program);
        c.args(args);
        c
    };
    if let Some(dir) = entry.work_dir.as_deref()
        && dir.is_dir()
    {
        cmd.current_dir(dir);
    }
    cmd.process_group(0)
        .env_remove("ZURA_HOST_DISPLAY")
        .env_remove("ZURA_HOST_RUNTIME")
        .env_remove("ZURA_HOST_BUS")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|_| "failed to launch application".to_string())
}
