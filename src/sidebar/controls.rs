use crate::{
    actions::{run_status_timeout, run_stdout_bounded},
    osd::model::{parse_brightnessctl_machine, parse_wpctl_volume},
    session::current_uid,
    sidebar::{model::SidebarSystemState, mpris::sanitize_display_text},
};
use rustix::process::{Pid, Signal, kill_process_group};
use std::{
    env,
    os::unix::process::CommandExt,
    process::{Child, Command as StdCommand, Stdio},
    time::Duration,
};
use tokio::process::Command;

const CTL_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_CTL_STDOUT: usize = 8192;

pub fn parse_uptime_seconds(raw: &str) -> Option<u64> {
    let first = raw.split_whitespace().next()?;
    let secs: f64 = first.parse().ok()?;
    if !secs.is_finite() || secs < 0.0 || secs > (u64::MAX as f64) {
        return None;
    }
    Some(secs as u64)
}

pub fn format_uptime(total_secs: u64) -> String {
    let days = total_secs / 86_400;
    let hours = (total_secs % 86_400) / 3600;
    let mins = (total_secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

pub async fn read_uptime() -> String {
    tokio::fs::read_to_string("/proc/uptime")
        .await
        .ok()
        .and_then(|s| parse_uptime_seconds(&s))
        .map(format_uptime)
        .unwrap_or_else(|| "0m".into())
}

pub async fn read_user_host() -> String {
    let user = env::var("USER")
        .ok()
        .map(|s| sanitize_display_text(&s, 32))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "user".into());
    let host = tokio::fs::read_to_string("/etc/hostname")
        .await
        .ok()
        .map(|s| sanitize_display_text(&s, 32))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "linux".into());
    format!("{user}@{host}")
}

/// Parse `nmcli -t -f WIFI g` and `nmcli -t -f TYPE,STATE,CONNECTION dev`.
pub fn parse_nmcli_wifi(radio_out: &str, dev_out: &str) -> (bool, String) {
    let enabled = radio_out
        .lines()
        .next()
        .is_some_and(|l| l.trim().eq_ignore_ascii_case("enabled"));
    if !enabled {
        return (false, String::new());
    }
    let mut active_conn = String::new();
    for line in dev_out.lines() {
        let parts = split_nmcli_terse(line);
        if parts.len() >= 3
            && (parts[0] == "wifi" || parts[0] == "ethernet")
            && parts[1] == "connected"
            && !parts[2].is_empty()
        {
            let name = sanitize_display_text(&parts[2], 36);
            if parts[0] == "wifi" {
                return (true, name);
            }
            if active_conn.is_empty() {
                active_conn = name;
            }
        }
    }
    (true, active_conn)
}

fn split_nmcli_terse(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                cur.push(next);
            }
        } else if c == ':' {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    parts.push(cur);
    parts
}

/// Parse `bluetoothctl show` and `bluetoothctl devices Connected`.
pub fn parse_bluetoothctl(show_out: &str, connected_out: &str) -> (bool, usize, String) {
    let powered = show_out.lines().any(|line| {
        let trimmed = line.trim();
        trimmed.eq_ignore_ascii_case("Powered: yes")
    });
    if !powered {
        return (false, 0, String::new());
    }
    let mut count = 0usize;
    let mut first_name = String::new();
    for line in connected_out.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Device ") {
            let mut split = rest.splitn(2, ' ');
            let _mac = split.next();
            let name = sanitize_display_text(split.next().unwrap_or(""), 32);
            count += 1;
            if first_name.is_empty() && !name.is_empty() {
                first_name = name;
            }
        }
    }
    (true, count, first_name)
}

pub fn parse_wpctl_mic(raw: &str) -> Option<bool> {
    parse_wpctl_volume(raw).map(|(_, muted)| muted)
}

pub async fn fetch_system_state(caffeine_active: bool, show_game_mode: bool) -> SidebarSystemState {
    let (
        user_host,
        uptime,
        wifi_res,
        dev_res,
        bt_show_res,
        bt_conn_res,
        sink_res,
        src_res,
        bri_res,
        nl_res,
        gm_res,
    ) = tokio::join!(
        read_user_host(),
        read_uptime(),
        stdout_text("nmcli", &["-t", "-f", "WIFI", "g"]),
        stdout_text("nmcli", &["-t", "-f", "TYPE,STATE,CONNECTION", "dev"]),
        stdout_text("bluetoothctl", &["show"]),
        stdout_text("bluetoothctl", &["devices", "Connected"]),
        stdout_text("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]),
        stdout_text("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]),
        stdout_text("brightnessctl", &["-m"]),
        check_night_light(),
        async {
            if show_game_mode {
                check_game_mode().await
            } else {
                false
            }
        },
    );

    let (wifi_enabled, wifi_ssid) = parse_nmcli_wifi(
        wifi_res.as_deref().unwrap_or(""),
        dev_res.as_deref().unwrap_or(""),
    );
    let (bluetooth_powered, bluetooth_connected, bluetooth_device) = parse_bluetoothctl(
        bt_show_res.as_deref().unwrap_or(""),
        bt_conn_res.as_deref().unwrap_or(""),
    );
    let (volume_available, volume_percent, audio_muted) =
        match sink_res.as_deref().and_then(parse_wpctl_volume) {
            Some((pct, muted)) => (true, pct, muted),
            None => (false, 0, false),
        };
    let (mic_available, mic_muted) = match src_res.as_deref().and_then(parse_wpctl_mic) {
        Some(muted) => (true, muted),
        None => (false, false),
    };
    let (brightness_available, brightness_percent) =
        match bri_res.as_deref().and_then(parse_brightnessctl_machine) {
            Some(pct) => (true, pct),
            None => (false, 50),
        };

    SidebarSystemState {
        user_host,
        uptime,
        wifi_enabled,
        wifi_ssid,
        bluetooth_powered,
        bluetooth_connected,
        bluetooth_device,
        caffeine_active,
        mic_available,
        mic_muted,
        night_light_active: nl_res,
        volume_available,
        audio_muted,
        volume_percent,
        brightness_available,
        brightness_percent,
        game_mode_active: gm_res,
    }
}

async fn stdout_text(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args).env("LC_ALL", "C");
    let (status, out) = run_stdout_bounded(&mut cmd, CTL_TIMEOUT, MAX_CTL_STDOUT, program)
        .await
        .ok()?;
    if !status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

async fn check_night_light() -> bool {
    let Ok(uid) = current_uid() else {
        return false;
    };
    let mut cmd = Command::new("pgrep");
    cmd.args(["-u", &uid.to_string(), "-x", "hyprsunset"]);
    run_status_timeout(&mut cmd, CTL_TIMEOUT, "pgrep")
        .await
        .is_ok_and(|s| s.success())
}

async fn check_game_mode() -> bool {
    let Some(out) = stdout_text("hyprctl", &["getoption", "animations:enabled"]).await else {
        return false;
    };
    out.lines().any(|l| {
        l.trim()
            .strip_prefix("int:")
            .is_some_and(|v| v.trim() == "0")
    })
}

pub async fn toggle_wifi(currently_enabled: bool) -> Result<(), String> {
    let target = if currently_enabled { "off" } else { "on" };
    let mut cmd = Command::new("nmcli");
    cmd.args(["radio", "wifi", target]).env("LC_ALL", "C");
    let status = run_status_timeout(&mut cmd, CTL_TIMEOUT, "nmcli").await?;
    if status.success() {
        Ok(())
    } else {
        Err("nmcli wifi toggle failed".into())
    }
}

pub async fn toggle_bluetooth(currently_powered: bool) -> Result<(), String> {
    let target = if currently_powered { "off" } else { "on" };
    let mut cmd = Command::new("bluetoothctl");
    cmd.args(["power", target]).env("LC_ALL", "C");
    let status = run_status_timeout(&mut cmd, CTL_TIMEOUT, "bluetoothctl").await?;
    if status.success() {
        Ok(())
    } else {
        Err("bluetoothctl power toggle failed".into())
    }
}

pub async fn toggle_mic() -> Result<(), String> {
    let mut cmd = Command::new("wpctl");
    cmd.args(["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]);
    let status = run_status_timeout(&mut cmd, CTL_TIMEOUT, "wpctl").await?;
    if status.success() {
        Ok(())
    } else {
        Err("wpctl mic mute toggle failed".into())
    }
}

pub async fn toggle_audio_mute() -> Result<(), String> {
    let mut cmd = Command::new("wpctl");
    cmd.args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]);
    let status = run_status_timeout(&mut cmd, CTL_TIMEOUT, "wpctl").await?;
    if status.success() {
        Ok(())
    } else {
        Err("wpctl audio mute toggle failed".into())
    }
}

pub async fn set_volume_percent(percent: u8) -> Result<(), String> {
    let clamped = percent.min(150);
    let arg = format!("{clamped}%");
    let mut cmd = Command::new("wpctl");
    cmd.args(["set-volume", "@DEFAULT_AUDIO_SINK@", &arg, "-l", "1.5"]);
    let status = run_status_timeout(&mut cmd, CTL_TIMEOUT, "wpctl").await?;
    if status.success() {
        Ok(())
    } else {
        Err("wpctl set-volume failed".into())
    }
}

pub async fn set_brightness_percent(percent: u8) -> Result<(), String> {
    let clamped = percent.clamp(1, 100);
    let arg = format!("{clamped}%");
    let mut cmd = Command::new("brightnessctl");
    cmd.args(["-m", "set", &arg]);
    let status = run_status_timeout(&mut cmd, CTL_TIMEOUT, "brightnessctl").await?;
    if status.success() {
        Ok(())
    } else {
        Err("brightnessctl set failed".into())
    }
}

pub async fn toggle_night_light(currently_active: bool) -> Result<(), String> {
    if currently_active {
        let uid = current_uid()?;
        let mut cmd = Command::new("pkill");
        cmd.args(["-u", &uid.to_string(), "-x", "hyprsunset"]);
        let status = run_status_timeout(&mut cmd, CTL_TIMEOUT, "pkill").await?;
        if status.success() || status.code() == Some(1) {
            Ok(())
        } else {
            Err("pkill hyprsunset failed".into())
        }
    } else {
        if check_night_light().await {
            return Ok(());
        }
        Command::new("hyprsunset")
            .args(["-t", "4000"])
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|_| "hyprsunset unavailable".to_string())
    }
}

pub async fn toggle_game_mode(currently_active: bool) -> Result<(), String> {
    let batch = if currently_active {
        "keyword animations:enabled 1; keyword decoration:blur:enabled 1"
    } else {
        "keyword animations:enabled 0; keyword decoration:blur:enabled 0"
    };
    let mut cmd = Command::new("hyprctl");
    cmd.args(["--batch", batch]);
    let status = run_status_timeout(&mut cmd, CTL_TIMEOUT, "hyprctl").await?;
    if status.success() {
        Ok(())
    } else {
        Err("hyprctl game mode toggle failed".into())
    }
}

/// Owns a background idle-inhibitor child process and guarantees PGID cleanup on stop or drop.
#[derive(Debug, Default)]
pub struct IdleInhibitor {
    child: Option<Child>,
}

impl IdleInhibitor {
    pub fn is_active(&mut self) -> bool {
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(None) => return true,
                Ok(Some(_)) | Err(_) => {
                    self.child = None;
                    return false;
                }
            }
        }
        false
    }

    pub fn take_child(&mut self) -> Option<Child> {
        self.child.take()
    }

    pub fn toggle(&mut self, custom: Option<&[String]>) -> Result<bool, String> {
        if self.is_active() {
            self.stop();
            Ok(false)
        } else {
            self.start(custom)?;
            Ok(true)
        }
    }

    pub fn start(&mut self, custom: Option<&[String]>) -> Result<(), String> {
        if self.is_active() {
            return Ok(());
        }
        let mut cmd = if let Some(argv) = custom {
            let (program, args) = argv.split_first().ok_or("empty inhibit command")?;
            let mut c = StdCommand::new(program);
            c.args(args);
            c
        } else {
            let mut c = StdCommand::new("systemd-inhibit");
            c.args([
                "--what=idle",
                "--who=zura-rice-rs",
                "--why=Caffeine",
                "--mode=block",
                "sleep",
                "infinity",
            ]);
            c
        };
        let child = cmd
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "idle inhibitor unavailable".to_string())?;
        self.child = Some(child);
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(child) = self.child.take() {
            reap_inhibitor_child(child);
        }
    }
}

pub fn reap_inhibitor_child(mut child: Child) {
    let pgid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
    if let Some(pid) = pgid {
        let _ = kill_process_group(pid, Signal::TERM);
    }
    let mut leader_exited = false;
    for _ in 0..5 {
        if matches!(child.try_wait(), Ok(Some(_))) {
            leader_exited = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // Always send SIGKILL to the process group to ensure no grandchild survives leader exit.
    if let Some(pid) = pgid {
        let _ = kill_process_group(pid, Signal::KILL);
    }
    if !leader_exited {
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for IdleInhibitor {
    fn drop(&mut self) {
        self.stop();
    }
}
