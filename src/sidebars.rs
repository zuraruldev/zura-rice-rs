use crate::{App, Message};
use chrono::Local;
use iced::{Task, window::Id};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use zura_rice_rs::sidebar::{
    controls,
    model::{LeftPage, QuickToggleId},
    mpris::{self, MediaAction},
};

impl App {
    pub(crate) fn toggle_left_sidebar(&mut self) -> Task<Message> {
        if self.left_sidebar.is_open() {
            return self.close_left_sidebar();
        }
        self.open_left_sidebar()
    }

    pub(crate) fn open_left_sidebar(&mut self) -> Task<Message> {
        if self.capture.is_active() || self.settings_busy() {
            return Task::none();
        }
        let close_others = Task::batch([
            self.close(),
            self.close_settings(),
            self.close_search(),
            self.close_right_sidebar(),
        ]);
        self.left_sidebar.open();
        self.right_sidebar.system.caffeine_active = self.inhibitor.is_active();
        let open_win = if self.left_win.is_none() {
            let id = Id::unique();
            self.left_win = Some(id);
            let settings = NewLayerShellSettings {
                size: Some((380, 0)),
                anchor: Anchor::Top | Anchor::Bottom | Anchor::Left,
                margin: Some((10, 0, 10, 10)),
                layer: Layer::Overlay,
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
                exclusive_zone: Some(-1),
                namespace: Some("zura-sidebar-left".into()),
                ..Default::default()
            };
            Task::done(Message::NewLayerShell { settings, id })
        } else {
            Task::none()
        };
        let refresh = self.refresh_sidebar_data(true);
        Task::batch([close_others, open_win, refresh])
    }

    pub(crate) fn close_left_sidebar(&mut self) -> Task<Message> {
        self.left_sidebar.close();
        self.sidebar_media_epoch = self.sidebar_media_epoch.wrapping_add(1);
        if !self.right_sidebar.is_open() {
            self.sidebar_system_epoch = self.sidebar_system_epoch.wrapping_add(1);
            self.right_sidebar.clear_transient();
        }
        if let Some(id) = self.left_win.take() {
            self.retire_window(id)
        } else {
            Task::none()
        }
    }

    pub(crate) fn toggle_right_sidebar(&mut self) -> Task<Message> {
        if self.right_sidebar.is_open() {
            return self.close_right_sidebar();
        }
        self.open_right_sidebar()
    }

    pub(crate) fn open_right_sidebar(&mut self) -> Task<Message> {
        if self.capture.is_active() || self.settings_busy() {
            return Task::none();
        }
        let close_others = Task::batch([
            self.close(),
            self.close_settings(),
            self.close_search(),
            self.close_left_sidebar(),
        ]);
        self.right_sidebar.open(Local::now().date_naive());
        self.right_sidebar.system.caffeine_active = self.inhibitor.is_active();
        self.brightness_dragging = false;
        self.volume_dragging = false;
        let open_win = if self.right_win.is_none() {
            let id = Id::unique();
            self.right_win = Some(id);
            let settings = NewLayerShellSettings {
                size: Some((400, 0)),
                anchor: Anchor::Top | Anchor::Bottom | Anchor::Right,
                margin: Some((10, 10, 10, 0)),
                layer: Layer::Overlay,
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
                exclusive_zone: Some(-1),
                namespace: Some("zura-sidebar-right".into()),
                ..Default::default()
            };
            Task::done(Message::NewLayerShell { settings, id })
        } else {
            Task::none()
        };
        let refresh = self.refresh_sidebar_data(false);
        Task::batch([close_others, open_win, refresh])
    }

    pub(crate) fn close_right_sidebar(&mut self) -> Task<Message> {
        self.right_sidebar.close();
        self.brightness_dragging = false;
        self.volume_dragging = false;
        if !self.left_sidebar.is_open() {
            self.sidebar_system_epoch = self.sidebar_system_epoch.wrapping_add(1);
            self.right_sidebar.clear_transient();
        }
        if let Some(id) = self.right_win.take() {
            self.retire_window(id)
        } else {
            Task::none()
        }
    }

    pub(crate) fn refresh_sidebar_data(&mut self, include_media: bool) -> Task<Message> {
        self.sidebar_system_epoch = self.sidebar_system_epoch.wrapping_add(1);
        let sys_epoch = self.sidebar_system_epoch;
        let caffeine = self.inhibitor.is_active();
        let show_game_mode = self.config.show_game_mode_toggle;
        let sys_task = Task::perform(
            controls::fetch_system_state(caffeine, show_game_mode),
            move |state| Message::SidebarSystemLoaded(sys_epoch, state),
        );
        if include_media {
            let media_task = self.refresh_media_only();
            Task::batch([sys_task, media_task])
        } else {
            sys_task
        }
    }

    pub(crate) fn set_left_page(&mut self, page: LeftPage) -> Task<Message> {
        self.left_sidebar.set_page(page);
        if page == LeftPage::Media {
            self.refresh_media_only()
        } else {
            Task::none()
        }
    }

    pub(crate) fn refresh_media_only(&mut self) -> Task<Message> {
        self.sidebar_media_epoch = self.sidebar_media_epoch.wrapping_add(1);
        let epoch = self.sidebar_media_epoch;
        Task::perform(mpris::discover_players(), move |players| {
            Message::SidebarPlayersLoaded(epoch, players)
        })
    }

    pub(crate) fn run_media_action(&self, bus_name: String, action: MediaAction) -> Task<Message> {
        Task::perform(
            mpris::send_action(bus_name, action),
            Message::SidebarMediaActionDone,
        )
    }

    pub(crate) fn handle_quick_toggle(&mut self, id: QuickToggleId) -> Task<Message> {
        match id {
            QuickToggleId::Wifi => {
                let current = self.right_sidebar.system.wifi_enabled;
                Task::perform(controls::toggle_wifi(current), Message::SidebarControlDone)
            }
            QuickToggleId::Bluetooth => {
                let current = self.right_sidebar.system.bluetooth_powered;
                Task::perform(
                    controls::toggle_bluetooth(current),
                    Message::SidebarControlDone,
                )
            }
            QuickToggleId::Caffeine => {
                if self.inhibitor.is_active() {
                    self.right_sidebar.system.caffeine_active = false;
                    if let Some(child) = self.inhibitor.take_child() {
                        return Task::perform(
                            async move {
                                let _ = tokio::task::spawn_blocking(move || {
                                    controls::reap_inhibitor_child(child);
                                })
                                .await;
                            },
                            |()| Message::Noop,
                        );
                    }
                    return Task::none();
                }
                match self.inhibitor.start(self.config.inhibit_command.as_deref()) {
                    Ok(()) => self.right_sidebar.system.caffeine_active = true,
                    Err(err) => eprintln!("caffeine: {err}"),
                }
                Task::none()
            }
            QuickToggleId::Mic => {
                if !self.right_sidebar.system.mic_available {
                    return Task::none();
                }
                Task::perform(controls::toggle_mic(), Message::SidebarControlDone)
            }
            QuickToggleId::NightLight => {
                if self.night_light_busy {
                    return Task::none();
                }
                self.night_light_busy = true;
                let current = self.right_sidebar.system.night_light_active;
                Task::perform(
                    controls::toggle_night_light(current),
                    Message::SidebarControlDone,
                )
            }
            QuickToggleId::AudioOutput => {
                Task::perform(controls::toggle_audio_mute(), Message::SidebarControlDone)
            }
            QuickToggleId::GameMode => {
                let current = self.right_sidebar.system.game_mode_active;
                Task::perform(
                    controls::toggle_game_mode(current),
                    Message::SidebarControlDone,
                )
            }
            QuickToggleId::ColorPicker => self.start_capture(false),
            QuickToggleId::Snip => self.start_capture(true),
        }
    }

    pub(crate) fn toggle_dnd(&mut self) -> Task<Message> {
        let now_dnd = self.notifications.toggle_dnd();
        if now_dnd {
            self.clear_visible_notifications()
        } else {
            Task::none()
        }
    }

    pub(crate) fn dismiss_history_notification(&mut self, id: u32) -> Task<Message> {
        if let Some((closed_id, reason)) = self.notifications.dismiss_history(id) {
            Task::batch([
                self.sync_notification_window(),
                self.emit_closed_signal(closed_id, reason),
            ])
        } else {
            Task::none()
        }
    }

    pub(crate) fn commit_brightness(&mut self) -> Task<Message> {
        self.brightness_dragging = false;
        if !self.right_sidebar.system.brightness_available {
            return Task::none();
        }
        let pct = self.right_sidebar.system.brightness_percent;
        Task::perform(
            controls::set_brightness_percent(pct),
            Message::SidebarControlDone,
        )
    }

    pub(crate) fn commit_volume(&mut self) -> Task<Message> {
        self.volume_dragging = false;
        let pct = self.right_sidebar.system.volume_percent;
        Task::perform(
            controls::set_volume_percent(pct),
            Message::SidebarControlDone,
        )
    }
}
