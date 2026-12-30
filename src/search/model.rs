use std::{fmt, path::PathBuf};

const MAX_VISIBLE_RESULTS: usize = 50;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    #[default]
    Apps,
    Clipboard,
    Emoji,
}

impl SearchMode {
    pub fn next(self) -> Self {
        match self {
            Self::Apps => Self::Clipboard,
            Self::Clipboard => Self::Emoji,
            Self::Emoji => Self::Apps,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Apps => "Apps",
            Self::Clipboard => "Clipboard",
            Self::Emoji => "Emoji",
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Self::Apps => "Search applications...",
            Self::Clipboard => "Search clipboard history...",
            Self::Emoji => "Search emoji...",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub exec: Vec<String>,
    pub terminal: bool,
    pub keywords: String,
    pub work_dir: Option<PathBuf>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ClipEntry {
    pub id: String,
    pub raw_line: String,
    pub preview: String,
    pub is_image: bool,
}

impl fmt::Debug for ClipEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipEntry")
            .field("id", &self.id)
            .field("is_image", &self.is_image)
            .field("preview", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiEntry {
    pub glyph: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchResult {
    App(AppEntry),
    Clip(ClipEntry),
    Emoji(EmojiEntry),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchAction {
    None,
    LaunchApp(AppEntry),
    CopyClip(String),
    DeleteClip(String),
    CopyEmoji(String),
}

pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let hay = candidate.to_lowercase();
    if hay.starts_with(&q) {
        return Some(10_000i32.saturating_sub(hay.len().min(2000) as i32));
    }
    if let Some(pos) = hay.find(&q) {
        let boundary = pos == 0
            || hay[..pos]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_alphanumeric());
        let bonus = if boundary { 6_000i32 } else { 3_000i32 };
        let pos_penalty = (pos.min(100_000) as i32).saturating_mul(8);
        return Some(
            bonus
                .saturating_sub(pos_penalty)
                .saturating_sub(hay.len().min(1000) as i32),
        );
    }
    let mut score = 1_000i32;
    let mut hay_iter = hay.chars().enumerate();
    let mut last_idx: Option<usize> = None;
    for qc in q.chars() {
        let (idx, _) = hay_iter.find(|(_, hc)| *hc == qc)?;
        if let Some(prev) = last_idx {
            let gap = idx.saturating_sub(prev + 1).min(100_000) as i32;
            score = score.saturating_sub(gap.saturating_mul(12));
        } else {
            let start = idx.min(100_000) as i32;
            score = score.saturating_sub(start.saturating_mul(4));
        }
        last_idx = Some(idx);
    }
    Some(score)
}

#[derive(Debug, Default, Clone)]
pub struct SearchState {
    open: bool,
    mode: SearchMode,
    query: String,
    selected: usize,
    apps: Vec<AppEntry>,
    clipboard: Vec<ClipEntry>,
    emojis: Vec<EmojiEntry>,
}

impl SearchState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn mode(&self) -> SearchMode {
        self.mode
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn clipboard_is_empty(&self) -> bool {
        self.clipboard.is_empty()
    }

    pub fn open(&mut self, mode: SearchMode) {
        self.clear_clipboard();
        self.open = true;
        self.mode = mode;
        self.clear_query();
        self.selected = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.clear_query();
        self.selected = 0;
        self.clear_clipboard();
    }

    pub fn set_mode(&mut self, mode: SearchMode) {
        if self.mode == SearchMode::Clipboard && mode != SearchMode::Clipboard {
            self.clear_clipboard();
        }
        self.mode = mode;
        self.clear_query();
        self.selected = 0;
    }

    pub fn set_query(&mut self, query: String) {
        self.query = query.chars().take(128).collect();
        self.selected = 0;
    }

    pub fn set_apps(&mut self, apps: Vec<AppEntry>) {
        self.apps = apps;
        self.clamp_selection();
    }

    pub fn set_clipboard(&mut self, entries: Vec<ClipEntry>) {
        if self.open && self.mode == SearchMode::Clipboard {
            self.clipboard = entries;
            self.clamp_selection();
        }
    }

    pub fn set_emojis(&mut self, emojis: Vec<EmojiEntry>) {
        self.emojis = emojis;
        self.clamp_selection();
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.filtered().len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let step = delta.rem_euclid(len as isize) as usize;
        self.selected = (self.selected + step) % len;
    }

    pub fn scroll_ratio(&self) -> f32 {
        let len = self.filtered().len();
        if len <= 1 {
            0.0
        } else {
            (self.selected as f32 / (len - 1) as f32).clamp(0.0, 1.0)
        }
    }

    pub fn select_index(&mut self, index: usize) {
        let len = self.filtered().len();
        if len > 0 {
            self.selected = index.min(len - 1);
        }
    }

    pub fn filtered(&self) -> Vec<SearchResult> {
        match self.mode {
            SearchMode::Apps => self.filtered_apps(),
            SearchMode::Clipboard => self.filtered_clipboard(),
            SearchMode::Emoji => self.filtered_emojis(),
        }
    }

    pub fn activate_selected(&self) -> SearchAction {
        let results = self.filtered();
        match results.get(self.selected) {
            Some(SearchResult::App(app)) => SearchAction::LaunchApp(app.clone()),
            Some(SearchResult::Clip(clip)) => SearchAction::CopyClip(clip.id.clone()),
            Some(SearchResult::Emoji(emoji)) => SearchAction::CopyEmoji(emoji.glyph.clone()),
            None => SearchAction::None,
        }
    }

    pub fn delete_selected(&self) -> SearchAction {
        if self.mode != SearchMode::Clipboard {
            return SearchAction::None;
        }
        match self.filtered().get(self.selected) {
            Some(SearchResult::Clip(clip)) => SearchAction::DeleteClip(clip.raw_line.clone()),
            _ => SearchAction::None,
        }
    }

    fn clear_query(&mut self) {
        self.query.clear();
        self.query.shrink_to_fit();
    }

    fn clear_clipboard(&mut self) {
        self.clipboard.clear();
        self.clipboard.shrink_to_fit();
    }

    fn clamp_selection(&mut self) {
        let len = self.filtered().len();
        if len == 0 {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(len - 1);
        }
    }

    fn filtered_apps(&self) -> Vec<SearchResult> {
        if self.query.trim().is_empty() {
            return self
                .apps
                .iter()
                .take(MAX_VISIBLE_RESULTS)
                .cloned()
                .map(SearchResult::App)
                .collect();
        }
        let mut scored: Vec<(i32, &AppEntry)> = self
            .apps
            .iter()
            .filter_map(|app| {
                let best = [
                    fuzzy_score(&self.query, &app.name).map(|s| s + 500),
                    fuzzy_score(&self.query, &app.generic_name),
                    fuzzy_score(&self.query, &app.keywords).map(|s| s - 200),
                ]
                .into_iter()
                .flatten()
                .max()?;
                Some((best, app))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        scored
            .into_iter()
            .take(MAX_VISIBLE_RESULTS)
            .map(|(_, a)| SearchResult::App(a.clone()))
            .collect()
    }

    fn filtered_clipboard(&self) -> Vec<SearchResult> {
        if self.query.trim().is_empty() {
            return self
                .clipboard
                .iter()
                .take(MAX_VISIBLE_RESULTS)
                .cloned()
                .map(SearchResult::Clip)
                .collect();
        }
        let mut scored: Vec<(i32, usize, &ClipEntry)> = self
            .clipboard
            .iter()
            .enumerate()
            .filter_map(|(idx, clip)| {
                fuzzy_score(&self.query, &clip.preview).map(|score| (score, idx, clip))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored
            .into_iter()
            .take(MAX_VISIBLE_RESULTS)
            .map(|(_, _, c)| SearchResult::Clip(c.clone()))
            .collect()
    }

    fn filtered_emojis(&self) -> Vec<SearchResult> {
        if self.query.trim().is_empty() {
            return self
                .emojis
                .iter()
                .take(MAX_VISIBLE_RESULTS)
                .cloned()
                .map(SearchResult::Emoji)
                .collect();
        }
        let mut scored: Vec<(i32, usize, &EmojiEntry)> = self
            .emojis
            .iter()
            .enumerate()
            .filter_map(|(idx, emoji)| {
                fuzzy_score(&self.query, &emoji.description)
                    .or_else(|| (emoji.glyph == self.query.trim()).then_some(20_000))
                    .map(|score| (score, idx, emoji))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored
            .into_iter()
            .take(MAX_VISIBLE_RESULTS)
            .map(|(_, _, e)| SearchResult::Emoji(e.clone()))
            .collect()
    }
}
