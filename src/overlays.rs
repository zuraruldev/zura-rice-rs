use crate::{App, Message, PendingCapture};
use iced::{
    Task,
    widget::{operation, scrollable::RelativeOffset},
    window::Id,
};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use std::time::Duration;
use zura_rice_rs::{
    actions,
    ipc::{Command, IpcRequest},
    notifications::{
        dbus::NotificationEvent,
        model::{CloseReason, IncomingNotification},
    },
    osd::{self, model::OsdKind},
    search::{
        self,
        model::{SearchAction, SearchMode},
    },
};

const OSD_DURATION_MS: u64 = 1800;
const CAPTURE_FALLBACK_MS: u64 = 1000;
const CAPTURE_IDLE_SETTLE_MS: u64 = 20;

impl App {
    pub(crate) fn retire_window(&mut self, id: Id) -> Task<Message> {
        if self.retired_windows.len() >= 32 {
            self.retired_windows.pop_front();
        }
        self.retired_windows.push_back(id);
        Task::done(Message::RemoveWindow(id))
    }

    pub(crate) fn is_overlay_or_retired(&self, id: Id) -> bool {
        id == self.bar
            || self.popup == Some(id)
            || self.settings_id() == Some(id)
            || self.search_win == Some(id)
            || self.osd_win == Some(id)
            || self.notif_win == Some(id)
            || self.left_win == Some(id)
            || self.right_win == Some(id)
            || self.retired_windows.contains(&id)
    }

    pub(crate) fn close_all_overlays(&mut self) -> Task<Message> {
        Task::batch([
            self.close(),
            self.close_search(),
            self.close_settings(),
            self.close_left_sidebar(),
            self.close_right_sidebar(),
            self.hide_osd(),
            self.clear_visible_notifications(),
        ])
    }

    pub(crate) fn handle_ipc(&mut self, req: IpcRequest) -> Task<Message> {
        match req.command {
            Command::Launcher => {
                let task = self.toggle_search(SearchMode::Apps);
                req.responder.respond("ok");
                task
            }
            Command::Clipboard => {
                let task = self.toggle_search(SearchMode::Clipboard);
                req.responder.respond("ok");
                task
            }
            Command::Emoji => {
                let task = self.toggle_search(SearchMode::Emoji);
                req.responder.respond("ok");
                task
            }
            Command::Settings | Command::Session => {
                if self.capture.is_active() || self.settings_busy() {
                    req.responder.respond("err: busy");
                    return Task::none();
                }
                let page = if req.command == Command::Settings {
                    crate::Page::Wallpaper
                } else {
                    crate::Page::Session
                };
                let task = self.open_settings(page);
                req.responder.respond("ok");
                task
            }
            Command::SidebarLeft => {
                let task = self.toggle_left_sidebar();
                req.responder.respond("ok");
                task
            }
            Command::SidebarRight => {
                let task = self.toggle_right_sidebar();
                req.responder.respond("ok");
                task
            }
            Command::ToggleDnd => {
                let task = self.toggle_dnd();
                req.responder.respond(if self.notifications.is_dnd() {
                    "on"
                } else {
                    "off"
                });
                task
            }
            Command::Close => {
                if self.settings_busy() {
                    req.responder.respond("err: busy");
                    return Task::none();
                }
                let task = self.close_all_overlays();
                req.responder.respond("ok");
                task
            }
            Command::Snip => self.trigger_capture(true, req.responder),
            Command::ColorPicker => self.trigger_capture(false, req.responder),
            Command::OsdVolume { percent, muted } => {
                let task = self.show_osd(OsdKind::Volume { percent, muted });
                req.responder.respond("ok");
                task
            }
            Command::OsdBrightness { percent } => {
                let task = self.show_osd(OsdKind::Brightness { percent });
                req.responder.respond("ok");
                task
            }
            Command::VolumeStep(delta) => {
                req.responder.respond("ok");
                Task::perform(osd::system::adjust_volume(delta), Message::OsdFetched)
            }
            Command::VolumeMute => {
                req.responder.respond("ok");
                Task::perform(osd::system::toggle_mute(), Message::OsdFetched)
            }
            Command::BrightnessStep(delta) => {
                req.responder.respond("ok");
                Task::perform(osd::system::adjust_brightness(delta), Message::OsdFetched)
            }
            Command::DismissNotification(id) => {
                let task = self.dismiss_notification(id, CloseReason::Dismissed);
                req.responder.respond("ok");
                task
            }
            Command::ClearNotifications => {
                let task = self.clear_notifications();
                req.responder.respond("ok");
                task
            }
            Command::Status => {
                let mut status = format!(
                    "search={} mode={} osd={} notifications={} popup={} left={} right={} dnd={} capture={} {}",
                    self.search.is_open(),
                    self.search.mode().label(),
                    self.osd.active.is_some(),
                    self.notifications.visible().len(),
                    self.popup.is_some(),
                    self.left_sidebar.is_open(),
                    self.right_sidebar.is_open(),
                    self.notifications.is_dnd(),
                    self.capture.is_active(),
                    self.settings_status(),
                );
                match self.session_mode {
                    zura_rice_rs::session::SessionMode::Isolated => {}
                    zura_rice_rs::session::SessionMode::Login => status.push_str(" session=login"),
                }
                req.responder.respond(status);
                Task::none()
            }
        }
    }

    fn toggle_search(&mut self, mode: SearchMode) -> Task<Message> {
        if self.search.is_open() && self.search.mode() == mode {
            return self.close_search();
        }
        self.open_search(mode)
    }

    pub(crate) fn open_search(&mut self, mode: SearchMode) -> Task<Message> {
        if self.capture.is_active() || self.settings_busy() {
            return Task::none();
        }
        let close_others = Task::batch([
            self.close(),
            self.close_settings(),
            self.close_left_sidebar(),
            self.close_right_sidebar(),
        ]);
        self.search.open(mode);
        let open_win = if self.search_win.is_none() {
            let id = Id::unique();
            self.search_win = Some(id);
            let settings = NewLayerShellSettings {
                size: Some((560, 440)),
                anchor: Anchor::Top,
                margin: Some((110, 0, 0, 0)),
                layer: Layer::Overlay,
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
                exclusive_zone: Some(-1),
                namespace: Some("zura-search".into()),
                ..Default::default()
            };
            Task::done(Message::NewLayerShell { settings, id })
        } else {
            Task::none()
        };
        let load = self.load_search_data(mode);
        let focus = operation::focus(search::view::INPUT_ID);
        Task::batch([close_others, open_win, load, focus])
    }

    pub(crate) fn switch_search_mode(&mut self, mode: SearchMode) -> Task<Message> {
        if !self.search.is_open() || self.capture.is_active() {
            return Task::none();
        }
        self.clipboard_epoch = self.clipboard_epoch.wrapping_add(1);
        self.search.set_mode(mode);
        Task::batch([
            self.load_search_data(mode),
            operation::focus(search::view::INPUT_ID),
        ])
    }

    pub(crate) fn close_search(&mut self) -> Task<Message> {
        self.clipboard_epoch = self.clipboard_epoch.wrapping_add(1);
        self.search.close();
        if let Some(id) = self.search_win.take() {
            self.retire_window(id)
        } else {
            Task::none()
        }
    }

    pub(crate) fn reload_clipboard(&mut self) -> Task<Message> {
        self.clipboard_epoch = self.clipboard_epoch.wrapping_add(1);
        let epoch = self.clipboard_epoch;
        Task::perform(search::clipboard::list(), move |res| {
            Message::ClipboardLoaded(epoch, res)
        })
    }

    fn load_search_data(&mut self, mode: SearchMode) -> Task<Message> {
        match mode {
            SearchMode::Apps => Task::perform(
                async {
                    tokio::task::spawn_blocking(search::apps::scan_applications)
                        .await
                        .unwrap_or_default()
                },
                Message::AppsLoaded,
            ),
            SearchMode::Clipboard => self.reload_clipboard(),
            SearchMode::Emoji => {
                let custom = self.config.emoji_file.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            search::emoji::load_emojis(custom.as_deref())
                        })
                        .await
                        .unwrap_or_else(|_| search::emoji::builtin_emojis())
                    },
                    Message::EmojisLoaded,
                )
            }
        }
    }

    pub(crate) fn scroll_search_selection(&self) -> Task<Message> {
        operation::snap_to(
            search::view::LIST_ID,
            RelativeOffset {
                x: None,
                y: Some(self.search.scroll_ratio()),
            },
        )
    }

    pub(crate) fn activate_search(&mut self, index: Option<usize>) -> Task<Message> {
        if let Some(idx) = index {
            self.search.select_index(idx);
        }
        let action = self.search.activate_selected();
        let close = self.close_search();
        let run = match action {
            SearchAction::LaunchApp(app) => {
                Task::perform(search::apps::launch(app), Message::ActionDone)
            }
            SearchAction::CopyClip(id) => Task::perform(
                async move { search::clipboard::copy_entry(&id).await },
                Message::ActionDone,
            ),
            SearchAction::CopyEmoji(glyph) => {
                Task::perform(search::emoji::copy_emoji(glyph), Message::ActionDone)
            }
            SearchAction::DeleteClip(_) | SearchAction::None => Task::none(),
        };
        Task::batch([close, run])
    }

    pub(crate) fn delete_search_clip(&mut self, index: Option<usize>) -> Task<Message> {
        if let Some(idx) = index {
            self.search.select_index(idx);
        }
        let SearchAction::DeleteClip(raw_line) = self.search.delete_selected() else {
            return Task::none();
        };
        Task::perform(
            async move { search::clipboard::delete_entry(&raw_line).await },
            Message::ClipboardDeleted,
        )
    }

    pub(crate) fn show_osd(&mut self, kind: OsdKind) -> Task<Message> {
        if self.capture.is_active() {
            return Task::none();
        }
        let epoch = self.osd.show(kind);
        let open_win = if self.osd_win.is_none() {
            let id = Id::unique();
            self.osd_win = Some(id);
            let settings = NewLayerShellSettings {
                size: Some((300, 58)),
                anchor: Anchor::Top,
                margin: Some((28, 0, 0, 0)),
                layer: Layer::Overlay,
                keyboard_interactivity: KeyboardInteractivity::None,
                exclusive_zone: Some(-1),
                events_transparent: true,
                namespace: Some("zura-osd".into()),
                ..Default::default()
            };
            Task::done(Message::NewLayerShell { settings, id })
        } else {
            Task::none()
        };
        let timer = Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(OSD_DURATION_MS)).await;
                epoch
            },
            Message::OsdExpired,
        );
        Task::batch([open_win, timer])
    }

    pub(crate) fn expire_osd(&mut self, epoch: u64) -> Task<Message> {
        if self.osd.expire(epoch) {
            self.hide_osd()
        } else {
            Task::none()
        }
    }

    pub(crate) fn hide_osd(&mut self) -> Task<Message> {
        self.osd.hide();
        if let Some(id) = self.osd_win.take() {
            self.retire_window(id)
        } else {
            Task::none()
        }
    }

    pub(crate) fn handle_notification_event(&mut self, event: NotificationEvent) -> Task<Message> {
        match event {
            NotificationEvent::Ready(handle) => {
                self.notif_signals = Some(handle);
                Task::none()
            }
            NotificationEvent::Incoming {
                notification,
                reply,
            } => self.push_notification(notification, reply),
            NotificationEvent::CloseRequested { id, sender } => {
                self.dismiss_notification_by_sender(id, sender.as_deref(), CloseReason::Closed)
            }
            NotificationEvent::Unavailable(reason) => {
                eprintln!("notifications unavailable: {reason}");
                Task::none()
            }
        }
    }

    fn push_notification(
        &mut self,
        incoming: IncomingNotification,
        reply: zura_rice_rs::notifications::dbus::IdReply,
    ) -> Task<Message> {
        let outcome = self.notifications.push(incoming);
        reply.send(outcome.id);
        let mut tasks = vec![self.sync_notification_window()];
        for evicted_id in outcome.evicted {
            tasks.push(self.emit_closed_signal(evicted_id, CloseReason::Expired));
        }
        if let Some(ms) = outcome.expire_ms {
            let id = outcome.id;
            let revision = outcome.revision;
            tasks.push(Task::perform(
                async move {
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    (id, revision)
                },
                |(id, rev)| Message::NotificationExpired(id, rev),
            ));
        }
        Task::batch(tasks)
    }

    pub(crate) fn dismiss_notification(&mut self, id: u32, reason: CloseReason) -> Task<Message> {
        let Some((closed_id, close_reason)) = self.notifications.dismiss(id, reason) else {
            return Task::none();
        };
        Task::batch([
            self.sync_notification_window(),
            self.emit_closed_signal(closed_id, close_reason),
        ])
    }

    fn dismiss_notification_by_sender(
        &mut self,
        id: u32,
        sender: Option<&str>,
        reason: CloseReason,
    ) -> Task<Message> {
        let Some((closed_id, close_reason)) =
            self.notifications.dismiss_by_sender(id, sender, reason)
        else {
            return Task::none();
        };
        Task::batch([
            self.sync_notification_window(),
            self.emit_closed_signal(closed_id, close_reason),
        ])
    }

    pub(crate) fn expire_notification(&mut self, id: u32, revision: u64) -> Task<Message> {
        let Some((closed_id, close_reason)) = self.notifications.expire(id, revision) else {
            return Task::none();
        };
        Task::batch([
            self.sync_notification_window(),
            self.emit_closed_signal(closed_id, close_reason),
        ])
    }

    pub(crate) fn invoke_notification_action(&mut self, id: u32, key: String) -> Task<Message> {
        let Some((closed_id, close_reason)) =
            self.notifications.dismiss(id, CloseReason::Dismissed)
        else {
            return Task::none();
        };
        let sync = self.sync_notification_window();
        let emit = if let Some(signals) = self.notif_signals.clone() {
            Task::perform(
                async move {
                    signals
                        .emit_action_and_closed(closed_id, key, close_reason)
                        .await;
                },
                |()| Message::Noop,
            )
        } else {
            Task::none()
        };
        Task::batch([sync, emit])
    }

    pub(crate) fn clear_visible_notifications(&mut self) -> Task<Message> {
        let cleared = self.notifications.clear_visible();
        let mut tasks = vec![self.sync_notification_window()];
        for (id, reason) in cleared {
            tasks.push(self.emit_closed_signal(id, reason));
        }
        Task::batch(tasks)
    }

    pub(crate) fn clear_notifications(&mut self) -> Task<Message> {
        let cleared = self.notifications.clear_all();
        let mut tasks = vec![self.sync_notification_window()];
        for (id, reason) in cleared {
            tasks.push(self.emit_closed_signal(id, reason));
        }
        Task::batch(tasks)
    }

    pub(crate) fn emit_closed_signal(&self, id: u32, reason: CloseReason) -> Task<Message> {
        if let Some(signals) = self.notif_signals.clone() {
            Task::perform(
                async move {
                    signals.emit_closed(id, reason).await;
                },
                |()| Message::Noop,
            )
        } else {
            Task::none()
        }
    }

    pub(crate) fn sync_notification_window(&mut self) -> Task<Message> {
        if self.notifications.is_empty() || self.capture.is_active() {
            if let Some(id) = self.notif_win.take() {
                return self.retire_window(id);
            }
            return Task::none();
        }
        let height = self.notifications.popup_height();
        if let Some(id) = self.notif_win {
            Task::done(Message::SizeChange {
                id,
                size: (360, height),
            })
        } else {
            let id = Id::unique();
            self.notif_win = Some(id);
            let settings = NewLayerShellSettings {
                size: Some((360, height)),
                anchor: Anchor::Top | Anchor::Right,
                margin: Some((14, 14, 0, 0)),
                layer: Layer::Overlay,
                keyboard_interactivity: KeyboardInteractivity::None,
                exclusive_zone: Some(-1),
                namespace: Some("zura-notifications".into()),
                ..Default::default()
            };
            Task::done(Message::NewLayerShell { settings, id })
        }
    }

    fn trigger_capture(
        &mut self,
        is_snip: bool,
        responder: zura_rice_rs::ipc::Responder,
    ) -> Task<Message> {
        if self.capture.is_active() {
            responder.respond("err: capture already active");
            return Task::none();
        }
        if self.settings_busy() {
            responder.respond("err: busy");
            return Task::none();
        }
        responder.respond("ok");
        self.start_capture(is_snip)
    }

    pub(crate) fn start_capture(&mut self, is_snip: bool) -> Task<Message> {
        if self.settings_busy() || !self.capture.begin() {
            return Task::none();
        }
        let mut waiting: Vec<Id> = [
            self.popup,
            self.settings_id(),
            self.search_win,
            self.osd_win,
            self.notif_win,
            self.left_win,
            self.right_win,
        ]
        .into_iter()
        .flatten()
        .collect();
        for &id in &self.retired_windows {
            if !waiting.contains(&id) {
                waiting.push(id);
            }
        }
        let close_all = self.close_all_overlays();
        self.capture_epoch = self.capture_epoch.wrapping_add(1);
        let epoch = self.capture_epoch;
        if waiting.is_empty() {
            return Task::batch([
                close_all,
                self.spawn_capture(is_snip, CAPTURE_IDLE_SETTLE_MS),
            ]);
        }
        self.pending_capture = Some(PendingCapture {
            is_snip,
            waiting,
            epoch,
        });
        let fallback = Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(CAPTURE_FALLBACK_MS)).await;
                epoch
            },
            Message::CaptureReady,
        );
        Task::batch([close_all, fallback])
    }

    pub(crate) fn on_overlay_closed_for_capture(&mut self, id: Id) -> Task<Message> {
        let ready = if let Some(pending) = &mut self.pending_capture {
            pending.waiting.retain(|&w| w != id);
            pending.waiting.is_empty()
        } else {
            false
        };
        if ready {
            let Some(pending) = self.pending_capture.take() else {
                return Task::none();
            };
            return self.spawn_capture(pending.is_snip, CAPTURE_IDLE_SETTLE_MS);
        }
        Task::none()
    }

    pub(crate) fn on_capture_fallback(&mut self, epoch: u64) -> Task<Message> {
        if self
            .pending_capture
            .as_ref()
            .is_some_and(|p| p.epoch == epoch)
            && self.pending_capture.take().is_some()
        {
            // Fail closed: do not capture if compositor did not acknowledge overlay closure.
            self.capture.finish();
            eprintln!("capture aborted: overlays did not close in time");
            return self.sync_notification_window();
        }
        Task::none()
    }

    fn spawn_capture(&self, is_snip: bool, settle_ms: u64) -> Task<Message> {
        if is_snip {
            let custom = self.config.snip_command.clone();
            Task::perform(
                actions::run_snip(custom, settle_ms),
                Message::CaptureFinished,
            )
        } else {
            let custom = self.config.color_picker_command.clone();
            Task::perform(
                actions::run_color_picker(custom, settle_ms),
                Message::CaptureFinished,
            )
        }
    }
}
