#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    Volume { percent: u8, muted: bool },
    Brightness { percent: u8 },
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OsdState {
    pub active: Option<OsdKind>,
    pub epoch: u64,
}

impl OsdState {
    pub fn show(&mut self, kind: OsdKind) -> u64 {
        self.epoch = self.epoch.wrapping_add(1);
        self.active = Some(kind);
        self.epoch
    }

    pub fn expire(&mut self, epoch: u64) -> bool {
        if self.epoch == epoch && self.active.is_some() {
            self.active = None;
            return true;
        }
        false
    }

    pub fn hide(&mut self) -> bool {
        if self.active.take().is_some() {
            self.epoch = self.epoch.wrapping_add(1);
            true
        } else {
            false
        }
    }
}

pub fn parse_wpctl_volume(output: &str) -> Option<(u8, bool)> {
    let trimmed = output.trim();
    let rest = trimmed.strip_prefix("Volume:")?.trim();
    let value_str = rest.split_whitespace().next()?;
    let ratio: f64 = value_str.parse().ok()?;
    if !ratio.is_finite() || ratio < 0.0 {
        return None;
    }
    let percent = (ratio * 100.0).round().clamp(0.0, 150.0) as u8;
    let muted = rest.contains("[MUTED]");
    Some((percent, muted))
}

pub fn parse_brightnessctl_machine(output: &str) -> Option<u8> {
    let line = output.lines().next()?.trim();
    let mut parts = line.split(',');
    let _device = parts.next()?;
    let _class = parts.next()?;
    let _current = parts.next()?;
    let pct_field = parts.next()?.strip_suffix('%')?;
    let percent: u8 = pct_field.parse().ok()?;
    Some(percent.min(100))
}
