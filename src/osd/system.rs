use crate::actions::{run_status_timeout, run_stdout_bounded};
use crate::osd::model::{OsdKind, parse_brightnessctl_machine, parse_wpctl_volume};
use std::time::Duration;
use tokio::process::Command;

const CMD_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_OSD_STDOUT: usize = 4096;

pub async fn adjust_volume(delta_percent: i8) -> Result<OsdKind, String> {
    let step = if delta_percent >= 0 {
        format!("{}%+", delta_percent)
    } else {
        format!("{}%-", delta_percent.unsigned_abs())
    };
    run_checked(
        "wpctl",
        &["set-volume", "@DEFAULT_AUDIO_SINK@", &step, "-l", "1.5"],
    )
    .await?;
    read_volume().await
}

pub async fn toggle_mute() -> Result<OsdKind, String> {
    run_checked("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]).await?;
    read_volume().await
}

pub async fn read_volume() -> Result<OsdKind, String> {
    let out = run_output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).await?;
    let (percent, muted) =
        parse_wpctl_volume(&out).ok_or_else(|| "could not parse wpctl volume".to_string())?;
    Ok(OsdKind::Volume { percent, muted })
}

pub async fn adjust_brightness(delta_percent: i8) -> Result<OsdKind, String> {
    let step = if delta_percent >= 0 {
        format!("{}%+", delta_percent)
    } else {
        format!("{}%-", delta_percent.unsigned_abs())
    };
    let out = run_output("brightnessctl", &["-m", "set", &step]).await?;
    let percent = parse_brightnessctl_machine(&out)
        .ok_or_else(|| "could not parse brightnessctl output".to_string())?;
    Ok(OsdKind::Brightness { percent })
}

async fn run_checked(program: &str, args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    let status = run_status_timeout(&mut cmd, CMD_TIMEOUT, program).await?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited non-zero"))
    }
}

async fn run_output(program: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    let (status, stdout) =
        run_stdout_bounded(&mut cmd, CMD_TIMEOUT, MAX_OSD_STDOUT, program).await?;
    if !status.success() {
        return Err(format!("{program} exited non-zero"));
    }
    Ok(String::from_utf8_lossy(&stdout).into_owned())
}
