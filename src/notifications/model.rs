use iced::widget::image::Handle;
use std::collections::VecDeque;

pub const MAX_VISIBLE_POPUPS: usize = 5;
pub const MAX_HISTORY: usize = 64;
pub const MAX_APP_CHARS: usize = 48;
pub const MAX_SUMMARY_CHARS: usize = 160;
pub const MAX_BODY_CHARS: usize = 512;
pub const MAX_ACTIONS: usize = 8;
pub const MAX_ICON_SIDE: i32 = 256;
pub const MAX_ROWSTRIDE_PAD: usize = 64;
pub const MAX_RAW_IMAGE_BYTES: usize =
    (MAX_ICON_SIDE as usize) * ((MAX_ICON_SIDE as usize) * 4 + MAX_ROWSTRIDE_PAD);
const MAX_TIMEOUT_MS: u64 = 60_000;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

impl Urgency {
    pub fn from_byte(value: u8) -> Self {
        match value {
            0 => Self::Low,
            2 => Self::Critical,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    Closed = 3,
}

#[derive(Debug, Clone)]
pub struct IncomingNotification {
    pub sender: Option<String>,
    pub app_name: String,
    pub replaces_id: u32,
    pub summary: String,
    pub body: String,
    pub actions: Vec<(String, String)>,
    pub urgency: Urgency,
    pub expire_timeout_ms: i32,
    pub icon: Option<Handle>,
}

#[derive(Debug, Clone)]
pub struct Notification {
    pub id: u32,
    pub sender: Option<String>,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<(String, String)>,
    pub urgency: Urgency,
    pub expire_ms: Option<u64>,
    pub icon: Option<Handle>,
    pub revision: u64,
    closed_emitted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushOutcome {
    pub id: u32,
    pub expire_ms: Option<u64>,
    pub revision: u64,
    pub evicted: Vec<u32>,
}

#[derive(Debug, Default, Clone)]
pub struct NotificationStore {
    next_id: u32,
    revision: u64,
    dnd: bool,
    visible: Vec<Notification>,
    history: VecDeque<Notification>,
}

impl NotificationStore {
    pub fn is_empty(&self) -> bool {
        self.visible.is_empty()
    }

    pub fn is_dnd(&self) -> bool {
        self.dnd
    }

    pub fn set_dnd(&mut self, dnd: bool) {
        self.dnd = dnd;
    }

    pub fn toggle_dnd(&mut self) -> bool {
        self.dnd = !self.dnd;
        self.dnd
    }

    pub fn visible(&self) -> &[Notification] {
        &self.visible
    }

    pub fn history(&self) -> &VecDeque<Notification> {
        &self.history
    }

    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    pub fn popup_height(&self) -> u32 {
        if self.visible.is_empty() {
            return 0;
        }
        let cards: u32 = self
            .visible
            .iter()
            .map(|n| {
                let mut h = 74u32;
                if !n.body.is_empty() {
                    let lines = (n.body.chars().count() as u32 / 40 + 1).min(5);
                    h += lines * 18;
                }
                if !n.actions.is_empty() {
                    h += 34;
                }
                h
            })
            .sum();
        let gaps = self.visible.len().saturating_sub(1) as u32 * 8;
        (cards + gaps + 16).clamp(84, 720)
    }

    pub fn push(&mut self, incoming: IncomingNotification) -> PushOutcome {
        self.revision = self.revision.wrapping_add(1);
        let revision = self.revision;
        let can_replace = incoming.replaces_id != 0
            && self.visible.iter().chain(self.history.iter()).any(|n| {
                n.id == incoming.replaces_id && sender_matches(&n.sender, &incoming.sender)
            });
        let id = if can_replace {
            incoming.replaces_id
        } else {
            self.allocate_id()
        };
        let expire_ms = if self.dnd {
            None
        } else {
            resolve_timeout(incoming.urgency, incoming.expire_timeout_ms)
        };
        let notification = Notification {
            id,
            sender: incoming.sender,
            app_name: truncate_bounded(&incoming.app_name, MAX_APP_CHARS),
            summary: truncate_bounded(&incoming.summary, MAX_SUMMARY_CHARS),
            body: truncate_bounded(&incoming.body, MAX_BODY_CHARS),
            actions: incoming
                .actions
                .into_iter()
                .filter(|(k, l)| !k.is_empty() && !l.is_empty())
                .take(MAX_ACTIONS)
                .map(|(k, l)| (truncate_bounded(&k, 64), truncate_bounded(&l, 48)))
                .collect(),
            urgency: incoming.urgency,
            expire_ms,
            icon: incoming.icon,
            revision,
            closed_emitted: false,
        };

        let mut evicted = Vec::new();
        if !self.dnd {
            if let Some(existing) = self.visible.iter_mut().find(|n| n.id == id) {
                *existing = notification.clone();
            } else {
                self.visible.insert(0, notification.clone());
                while self.visible.len() > MAX_VISIBLE_POPUPS {
                    if let Some(dropped) = self.visible.pop() {
                        self.mark_closed_in_history(dropped.id);
                        evicted.push(dropped.id);
                    }
                }
            }
        }

        let mut archived = notification;
        archived.icon = None;
        if let Some(existing) = self.history.iter_mut().find(|n| n.id == id) {
            *existing = archived;
        } else {
            self.history.push_front(archived);
            while self.history.len() > MAX_HISTORY {
                if let Some(dropped) = self.history.pop_back()
                    && !dropped.closed_emitted
                {
                    evicted.push(dropped.id);
                }
            }
        }

        PushOutcome {
            id,
            expire_ms,
            revision,
            evicted,
        }
    }

    pub fn dismiss(&mut self, id: u32, reason: CloseReason) -> Option<(u32, CloseReason)> {
        let idx = self.visible.iter().position(|n| n.id == id)?;
        self.visible.remove(idx);
        self.mark_closed_in_history(id);
        Some((id, reason))
    }

    pub fn dismiss_history(&mut self, id: u32) -> Option<(u32, CloseReason)> {
        let mut emit = false;
        if let Some(idx) = self.history.iter().position(|n| n.id == id) {
            let entry = self.history.remove(idx);
            if entry.is_some_and(|n| !n.closed_emitted) {
                emit = true;
            }
        }
        if let Some(idx) = self.visible.iter().position(|n| n.id == id) {
            self.visible.remove(idx);
            emit = true;
        }
        emit.then_some((id, CloseReason::Dismissed))
    }

    pub fn clear_visible(&mut self) -> Vec<(u32, CloseReason)> {
        let cleared: Vec<(u32, CloseReason)> = self
            .visible
            .drain(..)
            .map(|n| (n.id, CloseReason::Dismissed))
            .collect();
        for &(id, _) in &cleared {
            self.mark_closed_in_history(id);
        }
        cleared
    }

    pub fn dismiss_by_sender(
        &mut self,
        id: u32,
        sender: Option<&str>,
        reason: CloseReason,
    ) -> Option<(u32, CloseReason)> {
        let matches = |n: &Notification| {
            n.id == id
                && match (&n.sender, sender) {
                    (Some(owner), Some(caller)) => owner == caller,
                    (None, _) => true,
                    (Some(_), None) => false,
                }
        };
        let mut emit = false;
        if let Some(idx) = self.visible.iter().position(matches) {
            self.visible.remove(idx);
            emit = true;
        }
        if let Some(idx) = self.history.iter().position(matches)
            && let Some(removed) = self.history.remove(idx)
            && !removed.closed_emitted
        {
            emit = true;
        }
        emit.then_some((id, reason))
    }

    pub fn expire(&mut self, id: u32, revision: u64) -> Option<(u32, CloseReason)> {
        let idx = self
            .visible
            .iter()
            .position(|n| n.id == id && n.revision == revision)?;
        self.visible.remove(idx);
        self.mark_closed_in_history(id);
        Some((id, CloseReason::Expired))
    }

    pub fn clear_all(&mut self) -> Vec<(u32, CloseReason)> {
        let mut closed: Vec<(u32, CloseReason)> = self
            .visible
            .drain(..)
            .map(|n| (n.id, CloseReason::Dismissed))
            .collect();
        for &(id, _) in &closed {
            self.mark_closed_in_history(id);
        }
        for entry in self.history.drain(..) {
            if !entry.closed_emitted {
                closed.push((entry.id, CloseReason::Dismissed));
            }
        }
        self.history.shrink_to_fit();
        closed
    }

    fn mark_closed_in_history(&mut self, id: u32) {
        if let Some(entry) = self.history.iter_mut().find(|n| n.id == id) {
            entry.closed_emitted = true;
        }
    }

    fn allocate_id(&mut self) -> u32 {
        loop {
            self.next_id = self.next_id.wrapping_add(1);
            if self.next_id == 0 {
                self.next_id = 1;
            }
            if !self.visible.iter().any(|n| n.id == self.next_id)
                && !self.history.iter().any(|n| n.id == self.next_id)
            {
                return self.next_id;
            }
        }
    }
}

fn sender_matches(existing: &Option<String>, caller: &Option<String>) -> bool {
    match (existing, caller) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    }
}

fn resolve_timeout(urgency: Urgency, requested_ms: i32) -> Option<u64> {
    if requested_ms == 0 {
        return None;
    }
    if requested_ms > 0 {
        return Some((requested_ms as u64).min(MAX_TIMEOUT_MS));
    }
    match urgency {
        Urgency::Low => Some(3500),
        Urgency::Normal => Some(5000),
        Urgency::Critical => None,
    }
}

pub fn truncate_bounded(raw: &str, max_chars: usize) -> String {
    let trimmed_start = raw.trim_start();
    let collected: String = trimmed_start.chars().take(max_chars).collect();
    collected.trim_end().to_string()
}

pub fn validate_image_layout(
    width: i32,
    height: i32,
    rowstride: i32,
    has_alpha: bool,
    bits_per_sample: i32,
    channels: i32,
) -> Option<(usize, usize, usize, usize, usize)> {
    if !(1..=MAX_ICON_SIDE).contains(&width)
        || !(1..=MAX_ICON_SIDE).contains(&height)
        || bits_per_sample != 8
    {
        return None;
    }
    let expected_channels = if has_alpha { 4 } else { 3 };
    if channels != expected_channels {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    let stride = usize::try_from(rowstride).ok()?;
    let min_row = w.checked_mul(channels as usize)?;
    if stride < min_row || stride > min_row.saturating_add(MAX_ROWSTRIDE_PAD) {
        return None;
    }
    let required = (h - 1).checked_mul(stride)?.checked_add(min_row)?;
    if required > MAX_RAW_IMAGE_BYTES {
        return None;
    }
    Some((w, h, stride, min_row, required))
}

pub fn decode_hint_image(
    width: i32,
    height: i32,
    rowstride: i32,
    has_alpha: bool,
    bits_per_sample: i32,
    channels: i32,
    data: &[u8],
) -> Option<Handle> {
    let (w, h, stride, min_row, required) = validate_image_layout(
        width,
        height,
        rowstride,
        has_alpha,
        bits_per_sample,
        channels,
    )?;
    if data.len() < required || data.len() > MAX_RAW_IMAGE_BYTES {
        return None;
    }

    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &data[y * stride..y * stride + min_row];
        if has_alpha {
            rgba.extend_from_slice(row);
        } else {
            for px in row.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
    }
    Some(Handle::from_rgba(width as u32, height as u32, rgba))
}
