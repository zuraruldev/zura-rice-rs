use crate::sidebar::{calendar::CalendarMonth, mpris::MediaPlayer};
use chrono::{Local, NaiveDate};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum LeftPage {
    #[default]
    Home,
    Media,
}

impl LeftPage {
    pub fn toggle(self) -> Self {
        match self {
            Self::Home => Self::Media,
            Self::Media => Self::Home,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Media => "Media",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickToggleId {
    Wifi,
    Bluetooth,
    Caffeine,
    Mic,
    NightLight,
    ColorPicker,
    Snip,
    AudioOutput,
    GameMode,
}

pub fn enabled_toggles(show_audio: bool, show_game_mode: bool) -> Vec<QuickToggleId> {
    let mut list = vec![
        QuickToggleId::Wifi,
        QuickToggleId::Bluetooth,
        QuickToggleId::Caffeine,
        QuickToggleId::Mic,
        QuickToggleId::NightLight,
        QuickToggleId::ColorPicker,
        QuickToggleId::Snip,
    ];
    if show_audio {
        list.push(QuickToggleId::AudioOutput);
    }
    if show_game_mode {
        list.push(QuickToggleId::GameMode);
    }
    list
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarSystemState {
    pub user_host: String,
    pub uptime: String,
    pub wifi_enabled: bool,
    pub wifi_ssid: String,
    pub bluetooth_powered: bool,
    pub bluetooth_connected: usize,
    pub bluetooth_device: String,
    pub caffeine_active: bool,
    pub mic_available: bool,
    pub mic_muted: bool,
    pub night_light_active: bool,
    pub volume_available: bool,
    pub audio_muted: bool,
    pub volume_percent: u8,
    pub brightness_available: bool,
    pub brightness_percent: u8,
    pub game_mode_active: bool,
}

impl Default for SidebarSystemState {
    fn default() -> Self {
        Self {
            user_host: "user@linux".into(),
            uptime: "0m".into(),
            wifi_enabled: false,
            wifi_ssid: String::new(),
            bluetooth_powered: false,
            bluetooth_connected: 0,
            bluetooth_device: String::new(),
            caffeine_active: false,
            mic_available: false,
            mic_muted: false,
            night_light_active: false,
            volume_available: false,
            audio_muted: false,
            volume_percent: 50,
            brightness_available: false,
            brightness_percent: 50,
            game_mode_active: false,
        }
    }
}

impl SidebarSystemState {
    pub fn network_subtitle(&self) -> &str {
        if !self.wifi_enabled {
            "Off"
        } else if !self.wifi_ssid.is_empty() {
            &self.wifi_ssid
        } else {
            "Disconnected"
        }
    }

    pub fn bluetooth_subtitle(&self) -> String {
        if !self.bluetooth_powered {
            "Off".into()
        } else if !self.bluetooth_device.is_empty() && self.bluetooth_connected == 1 {
            self.bluetooth_device.clone()
        } else if self.bluetooth_connected > 0 {
            format!("{} connected", self.bluetooth_connected)
        } else {
            "Not connected".into()
        }
    }

    pub fn mic_subtitle(&self) -> &'static str {
        if !self.mic_available {
            "Unavailable"
        } else if self.mic_muted {
            "Muted"
        } else {
            "Active"
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct LeftSidebarState {
    open: bool,
    page: LeftPage,
    players: Vec<MediaPlayer>,
    selected_player: usize,
}

impl LeftSidebarState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn page(&self) -> LeftPage {
        self.page
    }

    pub fn players(&self) -> &[MediaPlayer] {
        &self.players
    }

    pub fn selected_player_index(&self) -> usize {
        self.selected_player
    }

    pub fn active_player(&self) -> Option<&MediaPlayer> {
        self.players
            .get(self.selected_player)
            .or_else(|| self.players.first())
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.players.clear();
        self.players.shrink_to_fit();
        self.selected_player = 0;
    }

    pub fn set_page(&mut self, page: LeftPage) {
        self.page = page;
    }

    pub fn toggle_page(&mut self) {
        self.page = self.page.toggle();
    }

    pub fn set_players(&mut self, players: Vec<MediaPlayer>) {
        if !self.open {
            return;
        }
        let previous_bus = self.active_player().map(|p| p.bus_name.clone());
        self.players = players;
        if let Some(prev) = previous_bus
            && let Some(idx) = self.players.iter().position(|p| p.bus_name == prev)
        {
            self.selected_player = idx;
        } else {
            self.selected_player = 0;
        }
    }

    pub fn select_player(&mut self, index: usize) {
        if index < self.players.len() {
            self.selected_player = index;
        }
    }
}

#[derive(Debug, Clone)]
pub struct RightSidebarState {
    open: bool,
    pub system: SidebarSystemState,
    pub calendar: CalendarMonth,
    pub today: NaiveDate,
}

impl Default for RightSidebarState {
    fn default() -> Self {
        let today = Local::now().date_naive();
        Self {
            open: false,
            system: SidebarSystemState::default(),
            calendar: CalendarMonth::from_date(today),
            today,
        }
    }
}

impl RightSidebarState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, today: NaiveDate) {
        self.open = true;
        self.today = today;
        self.calendar = CalendarMonth::from_date(today);
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn clear_transient(&mut self) {
        let caffeine = self.system.caffeine_active;
        self.system = SidebarSystemState {
            caffeine_active: caffeine,
            ..SidebarSystemState::default()
        };
    }

    pub fn prev_month(&mut self) {
        self.calendar = self.calendar.prev();
    }

    pub fn next_month(&mut self) {
        self.calendar = self.calendar.next();
    }

    pub fn jump_today(&mut self, today: NaiveDate) {
        self.today = today;
        self.calendar = CalendarMonth::from_date(today);
    }
}
