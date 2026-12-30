use crate::actions::{copy_to_clipboard, run_stdin_timeout, run_stdout_bounded};
use crate::search::model::ClipEntry;
use std::time::Duration;
use tokio::process::Command;

const CLIP_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_ENTRIES: usize = 500;
const MAX_LIST_BYTES: usize = 2 * 1024 * 1024;
const MAX_DECODE_BYTES: usize = 32 * 1024 * 1024;

pub fn parse_cliphist_line(line: &str) -> Option<ClipEntry> {
    let (id, rest) = line.split_once('\t')?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let preview: String = rest.chars().take(120).collect();
    let is_image = rest.starts_with("[[") && rest.contains("binary data") && rest.ends_with("]]");
    Some(ClipEntry {
        id: id.to_string(),
        raw_line: line.to_string(),
        preview,
        is_image,
    })
}

pub fn parse_cliphist_output(output: &str) -> Vec<ClipEntry> {
    output
        .lines()
        .filter_map(parse_cliphist_line)
        .take(MAX_ENTRIES)
        .collect()
}

pub async fn list() -> Result<Vec<ClipEntry>, String> {
    let mut cmd = Command::new("cliphist");
    cmd.arg("list");
    let (status, stdout) =
        run_stdout_bounded(&mut cmd, CLIP_TIMEOUT, MAX_LIST_BYTES, "clipboard list").await?;
    if !status.success() {
        return Err("clipboard list failed".into());
    }
    let text = String::from_utf8_lossy(&stdout);
    Ok(parse_cliphist_output(&text))
}

pub async fn copy_entry(id: &str) -> Result<(), String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("invalid clipboard entry id".into());
    }
    let mut cmd = Command::new("cliphist");
    cmd.args(["decode", id]);
    let (status, stdout) =
        run_stdout_bounded(&mut cmd, CLIP_TIMEOUT, MAX_DECODE_BYTES, "clipboard decode").await?;
    if !status.success() {
        return Err("clipboard decode failed".into());
    }
    // Never log decoded clipboard bytes.
    copy_to_clipboard(stdout, None).await
}

pub async fn delete_entry(raw_line: &str) -> Result<(), String> {
    if raw_line.is_empty() || raw_line.contains(['\r', '\n']) {
        return Err("invalid clipboard entry".into());
    }
    let mut payload = raw_line.as_bytes().to_vec();
    payload.push(b'\n');
    let mut cmd = Command::new("cliphist");
    cmd.arg("delete");
    let status = run_stdin_timeout(&mut cmd, &payload, CLIP_TIMEOUT, "clipboard delete").await?;
    if !status.success() {
        return Err("clipboard delete failed".into());
    }
    Ok(())
}
