mod desktop;
#[cfg(test)]
mod main_tests;
mod overlays;
mod panel;
mod settings;
mod sidebars;
mod tray_app;
use iced::{
    Element, Subscription, Task,
    widget::{Space, image::Handle, operation},
    window::{self, Id},
};
use iced_layershell::{
    build_pattern::daemon,
    reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings},
    settings::{LayerShellSettings, Settings},
    to_layer_message,
};
use settings::{Input, Page, Panel, Saved};
use std::{collections::VecDeque, path::PathBuf};
use zura_rice_rs::{
    actions::CaptureState,
    cli::{self, Invocation},
    clock::{self, ClockFace},
    config::Config,
    ipc::{self, IpcRequest},
    notifications::{
        self,
        dbus::{NotificationEvent, SignalHandle},
        model::{CloseReason, NotificationStore},
    },
    osd::{
        self,
        model::{OsdKind, OsdState},
    },
    search::{
        self,
        model::{AppEntry, ClipEntry, EmojiEntry, SearchMode, SearchState},
    },
    session::{Session, SessionMode},
    sidebar::{
        self,
        controls::IdleInhibitor,
        model::{LeftPage, LeftSidebarState, QuickToggleId, RightSidebarState, SidebarSystemState},
        mpris::{MediaAction, MediaPlayer},
    },
    tray::{
        bus::{self, Action, Item, Target},
        model::{Event, TrayState},
    },
    wallpaper,
};

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    SettingsInput(Id, Input),
    OpenSettings(Page),
    SettingsChoices(Id, Result<Vec<PathBuf>, String>),
    SettingsPreview(Id, u64, Result<Handle, &'static str>),
    SettingsSaved(Result<Box<Saved>, &'static str>),
    SessionActionDone(Id, Result<(), String>),
    Tick(ClockFace),
    Reload,
    Exit,
    Noop,
    Wallpaper(u64, Result<Handle, String>),
    Resize(Id, iced::Size),
    Closed(Id),
    Items(Vec<Item>),
    Primary(usize),
    Menu(usize),
    Choose(u64, i32),
    Back,
    Enter,
    Leave,
    PopupEnter,
    PopupLeave,
    LeftBoth(u64),
    Dismiss,
    Sent(Result<bus::Refresh, String>),
    Ipc(IpcRequest),
    SearchInput(String),
    SearchSubmit,
    OverlaySubmit(Id),
    SearchMode(SearchMode),
    OverlayMove(Id, isize),
    SearchActivate(usize),
    SearchDelete(usize),
    SearchDeleteSelected(Id),
    AppsLoaded(Vec<AppEntry>),
    ClipboardLoaded(u64, Result<Vec<ClipEntry>, String>),
    ClipboardDeleted(Result<(), String>),
    EmojisLoaded(Vec<EmojiEntry>),
    OsdFetched(Result<OsdKind, String>),
    OsdExpired(u64),
    Notification(NotificationEvent),
    NotificationDismiss(u32),
    NotificationAction(u32, String),
    NotificationExpired(u32, u64),
    NotificationHistoryDismiss(u32),
    NotificationClearAll,
    NotificationToggleDnd,
    LeftSidebarPage(LeftPage),
    CycleOverlayTab(Id),
    LeftSidebarClose,
    LeftSidebarOpenRight,
    LeftSidebarSelectPlayer(usize),
    LeftSidebarMediaAction(String, MediaAction),
    LeftSidebarRefreshMedia,
    RightSidebarClose,
    RightSidebarToggle(QuickToggleId),
    RightSidebarBrightnessChange(u8),
    RightSidebarBrightnessRelease,
    RightSidebarVolumeChange(u8),
    RightSidebarVolumeRelease,
    RightSidebarVolumeMute,
    RightSidebarPrevMonth,
    RightSidebarNextMonth,
    RightSidebarTodayMonth,
    SidebarSystemLoaded(u64, SidebarSystemState),
    SidebarPlayersLoaded(u64, Vec<MediaPlayer>),
    SidebarControlDone(Result<(), String>),
    SidebarMediaActionDone(Result<(), String>),
    CaptureReady(u64),
    CaptureFinished(Result<(), String>),
    ActionDone(Result<(), String>),
}
pub(crate) struct PendingCapture {
    pub(crate) is_snip: bool,
    pub(crate) waiting: Vec<Id>,
    pub(crate) epoch: u64,
}
struct App {
    socket_path: PathBuf,
    session_mode: SessionMode,
    size: (u32, u32),
    config: Config,
    face: ClockFace,
    wallpaper: Option<Handle>,
    generation: u64,
    desktop: Option<Id>,
    bar: Id,
    popup: Option<Id>,
    popup_entered: bool,
    search_win: Option<Id>,
    osd_win: Option<Id>,
    notif_win: Option<Id>,
    settings: Option<Panel>,
    saving_settings: bool,
    session_action: Option<Id>,
    reload_pending: bool,
    left_win: Option<Id>,
    right_win: Option<Id>,
    retired_windows: VecDeque<Id>,
    items: Vec<Item>,
    state: TrayState,
    target: Option<Target>,
    path: Vec<i32>,
    revision: u64,
    pointer_epoch: u64,
    clipboard_epoch: u64,
    sidebar_system_epoch: u64,
    sidebar_media_epoch: u64,
    brightness_dragging: bool,
    volume_dragging: bool,
    night_light_busy: bool,
    search: SearchState,
    osd: OsdState,
    notifications: NotificationStore,
    notif_signals: Option<SignalHandle>,
    left_sidebar: LeftSidebarState,
    right_sidebar: RightSidebarState,
    inhibitor: IdleInhibitor,
    capture: CaptureState,
    capture_epoch: u64,
    pending_capture: Option<PendingCapture>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: First call in main() before Tokio or Iced spawns any threads.
    unsafe { zura_rice_rs::session::tune_allocator() };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = match Invocation::parse(&args)? {
        Invocation::Help => {
            println!("{}", cli::help_text());
            return Ok(());
        }
        Invocation::Version => {
            println!("{}", cli::version_text());
            return Ok(());
        }
        Invocation::Ctl { mode, command } => return cli::run_ctl(mode, &command),
        Invocation::Daemon(mode) => mode,
    };
    let runtime = Session::preflight_runtime_for(mode)?;
    let _instance_lock = ipc::acquire_instance_lock(&runtime)?;
    Session::verify_wayland_protocols()?;
    let socket_path = ipc::socket_path(&runtime);
    iced_layershell::disable_clipboard();
    eprintln!("renderer: {}", std::any::type_name::<iced::Renderer>());
    daemon(
        move || App::new(socket_path.clone(), mode),
        || "zura-desktop".to_string(),
        App::update,
        App::view,
    )
    .subscription(App::subscriptions)
    .style(|_, _| iced::theme::Style {
        background_color: iced::Color::TRANSPARENT,
        text_color: iced::Color::WHITE,
    })
    .settings(Settings {
        layer_settings: LayerShellSettings {
            layer: Layer::Background,
            anchor: Anchor::Top | Anchor::Bottom | Anchor::Right | Anchor::Left,
            size: Some((0, 0)),
            keyboard_interactivity: KeyboardInteractivity::None,
            events_transparent: true,
            ..Default::default()
        },
        ..Default::default()
    })
    .run()?;
    Ok(())
}
impl App {
    pub(crate) fn settings_busy(&self) -> bool {
        self.saving_settings || self.session_action.is_some()
    }
    fn new(socket_path: PathBuf, session_mode: SessionMode) -> (Self, Task<Message>) {
        let bar = Id::unique();
        let mut app = Self {
            socket_path,
            session_mode,
            size: (1920, 1080),
            config: zura_rice_rs::preferences::startup_config().unwrap_or_else(|err| {
                eprintln!("{err}");
                Config::default()
            }),
            face: ClockFace::at(chrono::Local::now().naive_local()),
            wallpaper: None,
            generation: 0,
            desktop: None,
            bar,
            popup: None,
            popup_entered: false,
            search_win: None,
            osd_win: None,
            notif_win: None,
            settings: None,
            saving_settings: false,
            session_action: None,
            reload_pending: false,
            left_win: None,
            right_win: None,
            retired_windows: VecDeque::new(),
            items: vec![],
            state: TrayState::Hidden,
            target: None,
            path: vec![],
            revision: 0,
            pointer_epoch: 0,
            clipboard_epoch: 0,
            sidebar_system_epoch: 0,
            sidebar_media_epoch: 0,
            brightness_dragging: false,
            volume_dragging: false,
            night_light_busy: false,
            search: SearchState::default(),
            osd: OsdState::default(),
            notifications: NotificationStore::default(),
            notif_signals: None,
            left_sidebar: LeftSidebarState::default(),
            right_sidebar: RightSidebarState::default(),
            inhibitor: IdleInhibitor::default(),
            capture: CaptureState::default(),
            capture_epoch: 0,
            pending_capture: None,
        };
        let settings = NewLayerShellSettings {
            size: Some((2, 0)),
            anchor: Anchor::Left | Anchor::Top | Anchor::Bottom,
            layer: Layer::Top,
            keyboard_interactivity: KeyboardInteractivity::None,
            exclusive_zone: Some(-1),
            namespace: Some("zura-edge".into()),
            ..Default::default()
        };
        let task = Task::done(Message::NewLayerShell { settings, id: bar });
        let load = app.load();
        (app, Task::batch([task, load]))
    }
    fn subscriptions(&self) -> Subscription<Message> {
        use iced::{
            Event as IcedEvent,
            keyboard::{Event::KeyPressed, Key, key::Named},
        };
        Subscription::batch([
            Subscription::run(clock::ticks).map(Message::Tick),
            Subscription::run(zura_rice_rs::session::reload_signals).map(|()| Message::Reload),
            Subscription::run(zura_rice_rs::session::termination_signal).map(|()| Message::Exit),
            Subscription::run(bus::events).map(Message::Items),
            Subscription::run_with(self.socket_path.clone(), ipc::listen).map(Message::Ipc),
            Subscription::run(notifications::dbus::serve).map(Message::Notification),
            iced::event::listen_with(|event, status, id| match event {
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::ArrowLeft | Named::ArrowRight),
                    modified_key,
                    ..
                }) => Some(Message::SettingsInput(
                    id,
                    Input::Accept(modified_key == Key::Named(Named::ArrowRight)),
                )),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Dismiss),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::Enter),
                    repeat: false,
                    ..
                }) if status == iced::event::Status::Ignored => Some(Message::OverlaySubmit(id)),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::ArrowUp),
                    ..
                }) => Some(Message::OverlayMove(id, -1)),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::ArrowDown),
                    ..
                }) => Some(Message::OverlayMove(id, 1)),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::Tab),
                    modifiers,
                    ..
                }) if !modifiers.control() && !modifiers.alt() && !modifiers.logo() => {
                    Some(Message::CycleOverlayTab(id))
                }
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::Delete),
                    modifiers,
                    ..
                }) if modifiers.shift() && !modifiers.control() && !modifiers.alt() => {
                    Some(Message::SearchDeleteSelected(id))
                }
                IcedEvent::Window(
                    window::Event::Resized(size) | window::Event::Opened { size, .. },
                ) => Some(Message::Resize(id, size)),
                IcedEvent::Window(window::Event::Closed | window::Event::CloseRequested) => {
                    Some(Message::Closed(id))
                }
                _ => None,
            }),
        ])
    }
    fn view(&self, id: Id) -> Element<'_, Message> {
        if let Some(panel) = self.settings.as_ref().filter(|panel| panel.id == id) {
            panel.view(self)
        } else if self.bar == id {
            panel::bar(self)
        } else if self.popup == Some(id) {
            panel::menu(self)
        } else if self.search_win == Some(id) {
            search::view::view(
                &self.search,
                search::view::Callbacks {
                    on_input: Message::SearchInput,
                    on_submit: Message::SearchSubmit,
                    on_mode: Message::SearchMode,
                    on_activate: Message::SearchActivate,
                    on_delete: Message::SearchDelete,
                },
            )
        } else if self.osd_win == Some(id) {
            self.osd
                .active
                .map_or_else(|| Space::new().into(), osd::view::view)
        } else if self.notif_win == Some(id) {
            notifications::view::view(
                self.notifications.visible(),
                Message::NotificationDismiss,
                Message::NotificationAction,
            )
        } else if self.left_win == Some(id) {
            sidebar::left_view::view(
                &self.left_sidebar,
                &self.face,
                &self.right_sidebar.system,
                self.notifications.history_len(),
                self.notifications.is_dnd(),
                sidebar::left_view::LeftCallbacks {
                    on_page: Message::LeftSidebarPage,
                    on_close: Message::LeftSidebarClose,
                    on_open_right: Message::LeftSidebarOpenRight,
                    on_select_player: Message::LeftSidebarSelectPlayer,
                    on_media_action: Message::LeftSidebarMediaAction,
                    on_refresh_media: Message::LeftSidebarRefreshMedia,
                },
            )
        } else if self.right_win == Some(id) {
            sidebar::right_view::view(
                &self.right_sidebar,
                &self.notifications,
                self.config.show_audio_toggle,
                self.config.show_game_mode_toggle,
                sidebar::right_view::RightCallbacks {
                    on_settings: Message::OpenSettings(Page::Wallpaper),
                    on_session: Message::OpenSettings(Page::Session),
                    on_reload: Message::Reload,
                    on_close: Message::RightSidebarClose,
                    on_toggle: Message::RightSidebarToggle,
                    on_brightness_change: Message::RightSidebarBrightnessChange,
                    on_brightness_release: Message::RightSidebarBrightnessRelease,
                    on_volume_change: Message::RightSidebarVolumeChange,
                    on_volume_release: Message::RightSidebarVolumeRelease,
                    on_volume_mute: Message::RightSidebarVolumeMute,
                    on_toggle_dnd: Message::NotificationToggleDnd,
                    on_clear_notifications: Message::NotificationClearAll,
                    on_dismiss_notification: Message::NotificationHistoryDismiss,
                    on_prev_month: Message::RightSidebarPrevMonth,
                    on_next_month: Message::RightSidebarNextMonth,
                    on_today_month: Message::RightSidebarTodayMonth,
                },
            )
        } else if self.retired_windows.contains(&id) {
            Space::new().into()
        } else {
            desktop::view(self)
        }
    }
    fn load(&mut self) -> Task<Message> {
        self.generation += 1;
        let Some(path) = self.config.wallpaper.clone() else {
            self.wallpaper = None;
            return Task::none();
        };
        let size = self.size;
        let gen_id = self.generation;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    wallpaper::load(&path, size)
                        .map(|img| Handle::from_rgba(size.0, size.1, img.into_raw()))
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|v| v)
            },
            move |res| Message::Wallpaper(gen_id, res),
        )
    }
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SettingsInput(id, input) => return self.settings_input(id, input),
            Message::OpenSettings(page) => return self.open_settings(page),
            Message::SettingsChoices(id, choices) => {
                if let Some(p) = self.settings.as_mut().filter(|p| p.id == id) {
                    p.set_choices(choices, self.config.wallpaper.as_ref());
                }
            }
            Message::SettingsPreview(id, epoch, res) => {
                return self.settings_preview(id, epoch, res);
            }
            Message::SettingsSaved(res) => return self.settings_saved(res),
            Message::SessionActionDone(id, res) => return self.session_action_done(id, res),
            Message::OverlaySubmit(id) if self.settings_id() == Some(id) => {
                return self.settings_input(id, Input::Activate);
            }
            Message::OverlayMove(id, delta) if self.settings_id() == Some(id) => {
                return self.settings_input(id, Input::Move(delta));
            }
            Message::CycleOverlayTab(id) if self.settings_id() == Some(id) => {
                return self.settings_input(id, Input::Next);
            }
            Message::Resize(id, _) if self.search_win == Some(id) => {
                return operation::focus(search::view::INPUT_ID);
            }
            Message::Resize(id, size)
                if !self.is_overlay_or_retired(id)
                    && self.desktop.is_none_or(|desktop| desktop == id) =>
            {
                self.desktop = Some(id);
                let size = (size.width as u32, size.height as u32);
                if size != self.size && size.0 > 0 && size.1 > 0 {
                    self.size = size;
                    let close_settings = if self.settings_busy() {
                        Task::none()
                    } else {
                        self.close_settings()
                    };
                    return Task::batch([
                        self.close(),
                        self.close_search(),
                        close_settings,
                        self.load(),
                    ]);
                }
            }
            Message::Exit => {
                self.inhibitor.stop();
                return iced::exit();
            }
            Message::Tick(face) => self.face = face,
            Message::Reload if self.settings_busy() => self.reload_pending = true,
            Message::Reload => match zura_rice_rs::preferences::read_config() {
                Ok(config) => {
                    self.config = config;
                    eprintln!("settings: reloaded");
                    return Task::batch([self.close_settings(), self.load()]);
                }
                Err(e) => eprintln!("{e}"),
            },
            Message::Wallpaper(generation, res) if generation == self.generation => {
                self.wallpaper = res.map_err(|e| eprintln!("wallpaper: {e}")).ok()
            }
            Message::Items(items) => return self.items(items),
            Message::Enter => {
                if self.capture.is_active()
                    || self.settings.is_some()
                    || self.left_sidebar.is_open()
                    || self.right_sidebar.is_open()
                    || self.search.is_open()
                {
                    return Task::none();
                }
                self.pointer_epoch += 1;
                return self.edge(Event::Enter(!self.items.is_empty()));
            }
            Message::PopupEnter if self.popup.is_some() => {
                self.popup_entered = true;
                self.pointer_epoch += 1;
            }
            Message::PopupLeave if self.popup.is_some() => {
                let epoch = self.pointer_epoch;
                return Task::perform(
                    async { tokio::time::sleep(std::time::Duration::from_millis(250)).await },
                    move |()| Message::LeftBoth(epoch),
                );
            }
            Message::Leave if self.popup.is_some() => {
                // Hyprland sends wl_pointer.leave on the parent bar as soon as xdg_popup.grab
                // runs while the cursor is still on the tray icon. Only auto-hide after the
                // pointer has actually entered the popup.
                if !self.popup_entered {
                    return Task::none();
                }
                let epoch = self.pointer_epoch;
                return Task::perform(
                    async { tokio::time::sleep(std::time::Duration::from_millis(250)).await },
                    move |()| Message::LeftBoth(epoch),
                );
            }
            Message::LeftBoth(epoch)
                if epoch == self.pointer_epoch && self.popup.is_some() && self.popup_entered =>
            {
                return self.close();
            }
            Message::Leave => return self.edge(Event::Leave),
            Message::Dismiss if self.settings_busy() && self.settings.is_some() => {
                return Task::none();
            }
            Message::Dismiss if self.settings.is_some() => {
                if let Some(p) = &self.settings
                    && p.pending.is_some()
                {
                    return self.settings_input(p.id, Input::Cancel);
                }
                return self.close_settings();
            }
            Message::Dismiss => {
                return Task::batch([
                    self.close(),
                    self.close_search(),
                    self.close_left_sidebar(),
                    self.close_right_sidebar(),
                ]);
            }
            Message::Closed(id) => {
                if self.settings_id() == Some(id) {
                    self.settings = None;
                }
                self.retired_windows.retain(|&w| w != id);
                let mut tasks = Vec::new();
                if self.popup == Some(id) {
                    self.popup = None;
                    tasks.push(self.close());
                }
                if self.search_win == Some(id) {
                    self.search_win = None;
                    self.clipboard_epoch = self.clipboard_epoch.wrapping_add(1);
                    self.search.close();
                }
                if self.osd_win == Some(id) {
                    self.osd_win = None;
                    self.osd.hide();
                }
                if self.notif_win == Some(id) {
                    self.notif_win = None;
                    for (closed_id, reason) in self.notifications.clear_visible() {
                        tasks.push(self.emit_closed_signal(closed_id, reason));
                    }
                }
                if self.left_win == Some(id) {
                    self.left_win = None;
                    self.left_sidebar.close();
                }
                if self.right_win == Some(id) {
                    self.right_win = None;
                    self.right_sidebar.close();
                }
                tasks.push(self.on_overlay_closed_for_capture(id));
                return Task::batch(tasks);
            }
            Message::Menu(index) => return self.open(index),
            Message::Primary(index) => {
                if let Some(item) = self.items.get(index) {
                    if item.only_menu {
                        return self.open(index);
                    }
                    let target = item.target.clone();
                    let close = if self.popup.is_some() {
                        self.close()
                    } else {
                        Task::none()
                    };
                    return Task::batch([close, tray_app::send_tray(target, Action::Primary)]);
                }
            }
            Message::Choose(rev, id) => return self.choose(rev, id),
            Message::Back => {
                self.path.pop();
            }
            Message::Sent(Ok(Some(change))) => {
                let (old, new) = *change;
                if let Some(index) = self.items.iter().position(|i| i.target == old) {
                    let mut items = self.items.clone();
                    items[index].target = new;
                    return self.items(items);
                }
            }
            Message::Sent(Err(err)) => eprintln!("tray: {err}"),
            Message::Ipc(req) => return self.handle_ipc(req),
            Message::SearchInput(query) => self.search.set_query(query),
            Message::SearchSubmit if self.search.is_open() => return self.activate_search(None),
            Message::OverlaySubmit(id) if self.search_win == Some(id) && self.search.is_open() => {
                return self.activate_search(None);
            }
            Message::SearchMode(mode) => return self.switch_search_mode(mode),
            Message::OverlayMove(id, delta)
                if self.search_win == Some(id) && self.search.is_open() =>
            {
                self.search.move_selection(delta);
                return self.scroll_search_selection();
            }
            Message::SearchActivate(index) if self.search.is_open() => {
                return self.activate_search(Some(index));
            }
            Message::SearchDelete(index) if self.search.is_open() => {
                return self.delete_search_clip(Some(index));
            }
            Message::SearchDeleteSelected(id)
                if self.search_win == Some(id) && self.search.is_open() =>
            {
                return self.delete_search_clip(None);
            }
            Message::AppsLoaded(apps) => self.search.set_apps(apps),
            Message::ClipboardLoaded(epoch, Ok(entries)) if epoch == self.clipboard_epoch => {
                self.search.set_clipboard(entries);
            }
            Message::ClipboardLoaded(epoch, Err(err)) if epoch == self.clipboard_epoch => {
                eprintln!("{err}");
            }
            Message::ClipboardDeleted(Ok(()))
                if self.search.is_open() && self.search.mode() == SearchMode::Clipboard =>
            {
                return self.reload_clipboard();
            }
            Message::ClipboardDeleted(Err(err)) => eprintln!("{err}"),
            Message::EmojisLoaded(emojis) => self.search.set_emojis(emojis),
            Message::OsdFetched(Ok(kind)) => return self.show_osd(kind),
            Message::OsdFetched(Err(err)) => eprintln!("osd: {err}"),
            Message::OsdExpired(epoch) => return self.expire_osd(epoch),
            Message::Notification(event) => return self.handle_notification_event(event),
            Message::NotificationDismiss(id) => {
                return self.dismiss_notification(id, CloseReason::Dismissed);
            }
            Message::NotificationAction(id, key) => {
                return self.invoke_notification_action(id, key);
            }
            Message::NotificationExpired(id, rev) => return self.expire_notification(id, rev),
            Message::NotificationHistoryDismiss(id) => {
                return self.dismiss_history_notification(id);
            }
            Message::NotificationClearAll => return self.clear_notifications(),
            Message::NotificationToggleDnd => return self.toggle_dnd(),
            Message::LeftSidebarPage(page) => return self.set_left_page(page),
            Message::CycleOverlayTab(id) => {
                if self.search_win == Some(id) && self.search.is_open() {
                    return self.switch_search_mode(self.search.mode().next());
                }
                if self.left_win == Some(id) && self.left_sidebar.is_open() {
                    let next = self.left_sidebar.page().toggle();
                    return self.set_left_page(next);
                }
            }
            Message::LeftSidebarClose => return self.close_left_sidebar(),
            Message::LeftSidebarOpenRight => return self.open_right_sidebar(),
            Message::LeftSidebarSelectPlayer(idx) => self.left_sidebar.select_player(idx),
            Message::LeftSidebarMediaAction(bus, action) => {
                return self.run_media_action(bus, action);
            }
            Message::LeftSidebarRefreshMedia => return self.refresh_media_only(),
            Message::RightSidebarClose => return self.close_right_sidebar(),
            Message::RightSidebarToggle(id) => return self.handle_quick_toggle(id),
            Message::RightSidebarBrightnessChange(pct) => {
                self.brightness_dragging = true;
                self.right_sidebar.system.brightness_percent = pct.clamp(1, 100);
            }
            Message::RightSidebarBrightnessRelease => return self.commit_brightness(),
            Message::RightSidebarVolumeChange(pct) => {
                self.volume_dragging = true;
                self.right_sidebar.system.volume_percent = pct.min(150);
            }
            Message::RightSidebarVolumeRelease => return self.commit_volume(),
            Message::RightSidebarVolumeMute => {
                return self.handle_quick_toggle(QuickToggleId::AudioOutput);
            }
            Message::RightSidebarPrevMonth => self.right_sidebar.prev_month(),
            Message::RightSidebarNextMonth => self.right_sidebar.next_month(),
            Message::RightSidebarTodayMonth => {
                self.right_sidebar
                    .jump_today(chrono::Local::now().date_naive());
            }
            Message::SidebarSystemLoaded(epoch, mut state)
                if epoch == self.sidebar_system_epoch
                    && (self.left_sidebar.is_open() || self.right_sidebar.is_open()) =>
            {
                state.caffeine_active = self.inhibitor.is_active();
                if self.brightness_dragging {
                    state.brightness_percent = self.right_sidebar.system.brightness_percent;
                }
                if self.volume_dragging {
                    state.volume_percent = self.right_sidebar.system.volume_percent;
                }
                self.right_sidebar.system = state;
            }
            Message::SidebarPlayersLoaded(epoch, players) if epoch == self.sidebar_media_epoch => {
                self.left_sidebar.set_players(players);
            }
            Message::SidebarControlDone(res) => {
                self.night_light_busy = false;
                if let Err(err) = res {
                    eprintln!("sidebar control: {err}");
                }
                if self.right_sidebar.is_open() || self.left_sidebar.is_open() {
                    return self.refresh_sidebar_data(self.left_sidebar.is_open());
                }
            }
            Message::SidebarMediaActionDone(res) => {
                if let Err(err) = res {
                    eprintln!("media: {err}");
                }
                if self.left_sidebar.is_open() {
                    return self.refresh_media_only();
                }
            }
            Message::CaptureReady(epoch) => return self.on_capture_fallback(epoch),
            Message::CaptureFinished(res) => {
                self.pending_capture = None;
                self.capture.finish();
                if let Err(err) = res {
                    eprintln!("capture: {err}");
                }
                return self.sync_notification_window();
            }
            Message::ActionDone(Err(err)) => eprintln!("action: {err}"),
            _ => {}
        }
        Task::none()
    }
}
