use std::{
    process::{ExitStatus, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    time::{Instant, timeout, timeout_at},
};

const TOOL_TIMEOUT: Duration = Duration::from_secs(60);
const COPY_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_SLURP_BYTES: usize = 256;
const MAX_PNG_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CaptureState {
    active: bool,
}

impl CaptureState {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn begin(&mut self) -> bool {
        if self.active {
            return false;
        }
        self.active = true;
        true
    }

    pub fn finish(&mut self) {
        self.active = false;
    }
}

fn is_ascii_digits(raw: &str) -> bool {
    !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit())
}

pub fn validate_slurp_geometry(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let (pos, size) = trimmed
        .split_once(' ')
        .ok_or_else(|| "invalid selection geometry".to_string())?;
    let (x_str, y_str) = pos
        .split_once(',')
        .ok_or_else(|| "invalid selection origin".to_string())?;
    let (w_str, h_str) = size
        .split_once('x')
        .ok_or_else(|| "invalid selection dimensions".to_string())?;
    if !is_ascii_digits(x_str)
        || !is_ascii_digits(y_str)
        || !is_ascii_digits(w_str)
        || !is_ascii_digits(h_str)
    {
        return Err("selection coordinates must be unsigned integers".into());
    }
    let x: u32 = x_str.parse().map_err(|_| "invalid x coordinate")?;
    let y: u32 = y_str.parse().map_err(|_| "invalid y coordinate")?;
    let w: u32 = w_str.parse().map_err(|_| "invalid width")?;
    let h: u32 = h_str.parse().map_err(|_| "invalid height")?;
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err("selection dimensions out of range".into());
    }
    if x.checked_add(w).is_none() || y.checked_add(h).is_none() {
        return Err("selection bounds overflow".into());
    }
    Ok(format!("{x},{y} {w}x{h}"))
}

async fn kill_and_reap(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

pub(crate) async fn run_status_timeout(
    cmd: &mut Command,
    limit: Duration,
    label: &str,
) -> Result<ExitStatus, String> {
    let mut child = cmd
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{label} failed: {e}"))?;
    match timeout(limit, child.wait()).await {
        Ok(Ok(status)) => Ok(status),
        Ok(Err(e)) => {
            kill_and_reap(&mut child).await;
            Err(format!("{label} failed: {e}"))
        }
        Err(_) => {
            kill_and_reap(&mut child).await;
            Err(format!("{label} timed out"))
        }
    }
}

pub(crate) async fn run_stdout_bounded(
    cmd: &mut Command,
    limit: Duration,
    max_bytes: usize,
    label: &str,
) -> Result<(ExitStatus, Vec<u8>), String> {
    let mut child = cmd
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("{label} unavailable"))?;
    let Some(stdout) = child.stdout.take() else {
        kill_and_reap(&mut child).await;
        return Err(format!("{label} stdout unavailable"));
    };
    let deadline = Instant::now() + limit;
    let mut buf = Vec::new();
    let read_res = timeout_at(deadline, async {
        stdout
            .take((max_bytes + 1) as u64)
            .read_to_end(&mut buf)
            .await
    })
    .await;
    match read_res {
        Ok(Ok(_)) if buf.len() <= max_bytes => {}
        Ok(Ok(_)) => {
            kill_and_reap(&mut child).await;
            return Err(format!("{label} output exceeded limit"));
        }
        Ok(Err(_)) => {
            kill_and_reap(&mut child).await;
            return Err(format!("{label} read failed"));
        }
        Err(_) => {
            kill_and_reap(&mut child).await;
            return Err(format!("{label} timed out"));
        }
    }
    match timeout_at(deadline, child.wait()).await {
        Ok(Ok(status)) => Ok((status, buf)),
        Ok(Err(_)) => {
            kill_and_reap(&mut child).await;
            Err(format!("{label} failed"))
        }
        Err(_) => {
            kill_and_reap(&mut child).await;
            Err(format!("{label} timed out"))
        }
    }
}

pub(crate) async fn run_stdin_timeout(
    cmd: &mut Command,
    bytes: &[u8],
    limit: Duration,
    label: &str,
) -> Result<ExitStatus, String> {
    let mut child = cmd
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("{label} unavailable"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let write_res = timeout(limit, stdin.write_all(bytes)).await;
        drop(stdin);
        match write_res {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                kill_and_reap(&mut child).await;
                return Err(format!("{label} write failed"));
            }
            Err(_) => {
                kill_and_reap(&mut child).await;
                return Err(format!("{label} write timed out"));
            }
        }
    }
    match timeout(limit, child.wait()).await {
        Ok(Ok(status)) => Ok(status),
        Ok(Err(_)) => {
            kill_and_reap(&mut child).await;
            Err(format!("{label} failed"))
        }
        Err(_) => {
            kill_and_reap(&mut child).await;
            Err(format!("{label} timed out"))
        }
    }
}

pub async fn copy_to_clipboard(bytes: Vec<u8>, mime: Option<&str>) -> Result<(), String> {
    let mut cmd = Command::new("wl-copy");
    if let Some(content_type) = mime {
        cmd.arg("--type").arg(content_type);
    }
    let status = run_stdin_timeout(&mut cmd, &bytes, COPY_TIMEOUT, "wl-copy").await?;
    if !status.success() {
        return Err("wl-copy exited with error".into());
    }
    Ok(())
}

pub async fn run_snip(custom: Option<Vec<String>>, settle_ms: u64) -> Result<(), String> {
    if settle_ms > 0 {
        tokio::time::sleep(Duration::from_millis(settle_ms)).await;
    }
    if let Some(argv) = custom {
        return run_custom(&argv).await;
    }
    let mut slurp_cmd = Command::new("slurp");
    let (slurp_status, slurp_out) =
        run_stdout_bounded(&mut slurp_cmd, TOOL_TIMEOUT, MAX_SLURP_BYTES, "slurp").await?;
    if !slurp_status.success() {
        return Ok(());
    }
    let geom = validate_slurp_geometry(&String::from_utf8_lossy(&slurp_out))?;
    let mut grim_cmd = Command::new("grim");
    grim_cmd.args(["-g", &geom, "-"]);
    let (grim_status, grim_out) =
        run_stdout_bounded(&mut grim_cmd, TOOL_TIMEOUT, MAX_PNG_BYTES, "grim").await?;
    if !grim_status.success() || grim_out.is_empty() {
        return Err("grim capture failed".into());
    }
    copy_to_clipboard(grim_out, Some("image/png")).await
}

pub async fn run_color_picker(custom: Option<Vec<String>>, settle_ms: u64) -> Result<(), String> {
    if settle_ms > 0 {
        tokio::time::sleep(Duration::from_millis(settle_ms)).await;
    }
    if let Some(argv) = custom {
        return run_custom(&argv).await;
    }
    let mut cmd = Command::new("hyprpicker");
    cmd.args(["-a", "-n"]);
    let status = run_status_timeout(&mut cmd, TOOL_TIMEOUT, "hyprpicker").await?;
    if status.success() || status.code() == Some(1) {
        Ok(())
    } else {
        Err("hyprpicker failed".into())
    }
}

async fn run_custom(argv: &[String]) -> Result<(), String> {
    let (program, args) = argv.split_first().ok_or("empty custom command")?;
    let mut cmd = Command::new(program);
    cmd.args(args);
    let status = run_status_timeout(&mut cmd, TOOL_TIMEOUT, "capture command").await?;
    if status.success() {
        Ok(())
    } else {
        Err("capture command exited non-zero".into())
    }
}

pub async fn run_session_command(argv: Vec<String>) -> Result<(), String> {
    const SESSION_TIMEOUT: Duration = Duration::from_secs(30);
    let (program, args) = argv.split_first().ok_or("empty session command")?;
    let mut cmd = Command::new(program);
    cmd.args(args);
    let status = run_status_timeout(&mut cmd, SESSION_TIMEOUT, "session command").await?;
    if status.success() {
        Ok(())
    } else if let Some(code) = status.code() {
        Err(format!("session command exited with code {code}"))
    } else {
        Err("session command terminated by signal".into())
    }
}
