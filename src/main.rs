mod desktop;
mod overlays;
mod panel;
use iced::{
    Element, Subscription, Task,
    widget::{Space, image::Handle, operation},
    window::{self, Id},
};
use iced_layershell::{
    actions::IcedNewPopupSettings,
    build_pattern::daemon,
    reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings},
    settings::{LayerShellSettings, Settings},
    to_layer_message,
};
use std::{collections::VecDeque, path::PathBuf};
use zura_rice_rs::{
    actions::CaptureState,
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
    session::Session,
    tray::{
        bus::{self, Action, Item, Target},
        model::{Effect, Event, TrayState},
    },
    wallpaper,
};

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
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
    LeftBoth(u64),
    Dismiss,
    Sent(Result<bus::Refresh, String>),
    Ipc(IpcRequest),
    SearchInput(String),
    SearchSubmit,
    SearchKeySubmit(Id),
    SearchMode(SearchMode),
    SearchCycleMode(Id),
    SearchMove(Id, isize),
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
    size: (u32, u32),
    config: Config,
    face: ClockFace,
    wallpaper: Option<Handle>,
    generation: u64,
    desktop: Option<Id>,
    bar: Id,
    popup: Option<Id>,
    search_win: Option<Id>,
    osd_win: Option<Id>,
    notif_win: Option<Id>,
    retired_windows: VecDeque<Id>,
    items: Vec<Item>,
    state: TrayState,
    target: Option<Target>,
    path: Vec<i32>,
    revision: u64,
    pointer_epoch: u64,
    clipboard_epoch: u64,
    search: SearchState,
    osd: OsdState,
    notifications: NotificationStore,
    notif_signals: Option<SignalHandle>,
    capture: CaptureState,
    capture_epoch: u64,
    pending_capture: Option<PendingCapture>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("ctl") {
        let runtime = Session::preflight_runtime()?;
        let command = ipc::Command::from_args(&args[1..])?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let reply = rt.block_on(ipc::send(&ipc::socket_path(&runtime), &command))?;
        println!("{reply}");
        if reply.starts_with("err:") {
            return Err(reply.into());
        }
        return Ok(());
    }
    let runtime = Session::preflight_runtime()?;
    Session::preflight()?;
    let socket_path = ipc::socket_path(&runtime);
    iced_layershell::disable_clipboard();
    eprintln!("renderer: {}", std::any::type_name::<iced::Renderer>());
    daemon(
        move || App::new(socket_path.clone()),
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
fn termination() -> impl iced::futures::Stream<Item = Message> {
    iced::futures::stream::once(async {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        let mut sigint =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).ok();
        match (sigterm.as_mut(), sigint.as_mut()) {
            (Some(term), Some(int)) => {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = int.recv() => {}
                }
            }
            (Some(term), None) => {
                term.recv().await;
            }
            (None, Some(int)) => {
                int.recv().await;
            }
            (None, None) => eprintln!("signal setup: failed to install SIGTERM/SIGINT handlers"),
        }
        Message::Exit
    })
}
fn reloads() -> impl iced::futures::Stream<Item = Message> {
    use iced::futures::SinkExt;
    iced::stream::channel(1, async |mut out| {
        let mut signals =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("reload unavailable: {e}");
                    return;
                }
            };
        while signals.recv().await.is_some() {
            if out.send(Message::Reload).await.is_err() {
                return;
            }
        }
    })
}
impl App {
    fn new(socket_path: PathBuf) -> (Self, Task<Message>) {
        let bar = Id::unique();
        let mut app = Self {
            socket_path,
            size: (1920, 1080),
            config: Config::read().unwrap_or_else(|err| {
                eprintln!("{err}");
                Config::default()
            }),
            face: ClockFace::at(chrono::Local::now().naive_local()),
            wallpaper: None,
            generation: 0,
            desktop: None,
            bar,
            popup: None,
            search_win: None,
            osd_win: None,
            notif_win: None,
            retired_windows: VecDeque::new(),
            items: vec![],
            state: TrayState::Hidden,
            target: None,
            path: vec![],
            revision: 0,
            pointer_epoch: 0,
            clipboard_epoch: 0,
            search: SearchState::default(),
            osd: OsdState::default(),
            notifications: NotificationStore::default(),
            notif_signals: None,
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
            Subscription::run(reloads),
            Subscription::run(termination),
            Subscription::run(bus::events).map(Message::Items),
            Subscription::run_with(self.socket_path.clone(), ipc::listen).map(Message::Ipc),
            Subscription::run(notifications::dbus::serve).map(Message::Notification),
            iced::event::listen_with(|event, status, id| match event {
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Dismiss),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::Enter),
                    ..
                }) if status == iced::event::Status::Ignored => Some(Message::SearchKeySubmit(id)),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::ArrowUp),
                    ..
                }) => Some(Message::SearchMove(id, -1)),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::ArrowDown),
                    ..
                }) => Some(Message::SearchMove(id, 1)),
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::Tab),
                    ..
                }) => Some(Message::SearchCycleMode(id)),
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
        if self.bar == id {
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
    fn edge(&mut self, event: Event) -> Task<Message> {
        let old = self.state;
        self.state = old.transition(event).0;
        if old.input_width() != self.state.input_width() {
            Task::done(Message::SizeChange {
                id: self.bar,
                size: (self.state.input_width(), 0),
            })
        } else {
            Task::none()
        }
    }
    pub(crate) fn close(&mut self) -> Task<Message> {
        self.pointer_epoch += 1;
        self.target = None;
        self.path.clear();
        let remove = self
            .popup
            .take()
            .map_or_else(Task::none, |id| self.retire_window(id));
        Task::batch([
            remove,
            self.edge(Event::Dismiss),
            Task::done(Message::KeyboardInteractivityChange {
                id: self.bar,
                keyboard_interactivity: KeyboardInteractivity::None,
            }),
        ])
    }
    fn open(&mut self, index: usize) -> Task<Message> {
        let Some(item) = self.items.get(index) else {
            return Task::none();
        };
        if self.state != TrayState::Bar || item.target.menu.is_none() {
            return Task::none();
        }
        self.revision += 1;
        let target = item.target.clone();
        let id = Id::unique();
        let h = (target.entries.len() as u32 * 38 + 18).clamp(54, 480);
        let anchor_y = self
            .size
            .1
            .saturating_sub((self.items.len() - index - 1) as u32 * 40 + 6);
        let settings =
            IcedNewPopupSettings::new(self.bar, (238, h), (46, anchor_y as i32 - 2, 2, 2));
        self.target = Some(target.clone());
        self.popup = Some(id);
        Task::batch([
            self.edge(Event::Open(self.revision)),
            Task::done(Message::KeyboardInteractivityChange {
                id: self.bar,
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
            }),
            Task::done(Message::NewPopUp { settings, id }),
            send(target, Action::Show(0)),
        ])
    }
    fn choose(&mut self, revision: u64, id: i32) -> Task<Message> {
        let Some(target) = self.target.clone() else {
            return Task::none();
        };
        if revision != self.revision {
            return Task::none();
        }
        let Some(entry) = panel::level(&target.entries, &self.path)
            .and_then(|v| v.iter().find(|e| e.id == id && e.enabled && !e.separator))
        else {
            return Task::none();
        };
        if entry.submenu {
            self.path.push(id);
            return send(target, Action::Show(id));
        }
        match self
            .state
            .transition(Event::Select {
                revision,
                id,
                enabled: true,
            })
            .1
        {
            Effect::Click(i) => Task::batch([self.close(), send(target, Action::Click(i))]),
            _ => Task::none(),
        }
    }
    fn items(&mut self, items: Vec<Item>) -> Task<Message> {
        self.items = items;
        if self.items.is_empty() {
            return self.close();
        }
        if let Some(old) = &self.target {
            let Some(new) = self.items.iter().find(|i| {
                i.target.owner == old.owner
                    && i.target.path == old.path
                    && i.target.menu == old.menu
            }) else {
                return self.close();
            };
            if new.target != *old {
                self.revision += 1;
                self.state = TrayState::Menu(self.revision);
                self.target = Some(new.target.clone());
                if panel::level(&new.target.entries, &self.path).is_none() {
                    self.path.clear();
                }
            }
        }
        Task::none()
    }
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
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
                    return Task::batch([self.close(), self.close_search(), self.load()]);
                }
            }
            Message::Exit => {
                return iced::exit();
            }
            Message::Tick(face) => self.face = face,
            Message::Reload => match Config::read() {
                Ok(config) => {
                    self.config = config;
                    return self.load();
                }
                Err(e) => eprintln!("{e}"),
            },
            Message::Wallpaper(generation, res) if generation == self.generation => {
                self.wallpaper = res.map_err(|e| eprintln!("wallpaper: {e}")).ok()
            }
            Message::Items(items) => return self.items(items),
            Message::Enter => {
                if self.capture.is_active() {
                    return Task::none();
                }
                self.pointer_epoch += 1;
                return self.edge(Event::Enter(!self.items.is_empty()));
            }
            Message::Leave if self.popup.is_some() => {
                // Crossing into the other surface delivers Leave before Enter.
                let epoch = self.pointer_epoch;
                return Task::perform(
                    async { tokio::time::sleep(std::time::Duration::from_millis(200)).await },
                    move |()| Message::LeftBoth(epoch),
                );
            }
            Message::LeftBoth(epoch) if epoch == self.pointer_epoch && self.popup.is_some() => {
                return self.close();
            }
            Message::Leave => return self.edge(Event::Leave),
            Message::Dismiss => return Task::batch([self.close(), self.close_search()]),
            Message::Closed(id) => {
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
                    for (closed_id, reason) in self.notifications.clear_all() {
                        tasks.push(self.emit_closed_signal(closed_id, reason));
                    }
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
                    return Task::batch([close, send(target, Action::Primary)]);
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
            Message::SearchKeySubmit(id)
                if self.search_win == Some(id) && self.search.is_open() =>
            {
                return self.activate_search(None);
            }
            Message::SearchMode(mode) => return self.switch_search_mode(mode),
            Message::SearchCycleMode(id)
                if self.search_win == Some(id) && self.search.is_open() =>
            {
                return self.switch_search_mode(self.search.mode().next());
            }
            Message::SearchMove(id, delta)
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
fn send(target: Target, action: Action) -> Task<Message> {
    Task::perform(bus::activate(target, action), Message::Sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zura_rice_rs::notifications::model::{IncomingNotification, Urgency};

    fn app() -> App {
        App::new(PathBuf::from("/tmp/zura-unit.sock")).0
    }
    #[test]
    fn stale_decode_cannot_replace_current_image() {
        let mut app = app();
        let image = Handle::from_rgba(1, 1, vec![0, 0, 0, 255]);
        let _ = app.update(Message::Wallpaper(app.generation, Ok(image.clone())));
        let _ = app.update(Message::Wallpaper(app.generation - 1, Err("late".into())));
        assert_eq!(app.wallpaper.as_ref().map(Handle::id), Some(image.id()));
        let _ = app.update(Message::Wallpaper(app.generation, Err("unreadable".into())));
        assert!(app.wallpaper.is_none());
    }
    #[test]
    fn crossing_to_popup_invalidates_pending_hide() {
        let mut app = app();
        app.popup = Some(Id::unique());
        app.state = TrayState::Menu(42);
        let epoch = app.pointer_epoch;
        let _ = app.update(Message::Leave);
        let _ = app.update(Message::Enter);
        let _ = app.update(Message::LeftBoth(epoch));
        assert!(app.popup.is_some());
        let _ = app.update(Message::LeftBoth(app.pointer_epoch));
        assert!(app.popup.is_none());
    }
    #[test]
    fn removal_dismisses_menu_and_rejects_clicks() {
        let mut app = app();
        let _ = app.update(Message::Menu(3));
        assert_eq!(app.popup, None);
        let item = Item {
            target: Target {
                registration: ":1.9/Item".into(),
                owner: ":1.9".into(),
                path: "/Item".into(),
                menu: Some("/Menu".into()),
                revision: 3,
                entries: vec![],
            },
            name: "Fixture".into(),
            icon: None,
            only_menu: true,
        };
        let _ = app.items(vec![item.clone()]);
        let _ = app.update(Message::Enter);
        let _ = app.update(Message::Primary(0));
        assert!(app.popup.is_some());
        let _ = app.choose(0, 99);
        let _ = app.choose(app.revision, 99);
        assert!(app.popup.is_some());
        let _ = app.items(vec![Item {
            target: Target {
                owner: ":1.10".into(),
                ..item.target.clone()
            },
            ..item
        }]);
        assert_eq!(app.popup, None);
        assert_eq!(app.state, TrayState::Hidden);
    }
    #[test]
    fn snip_closes_all_active_overlays_and_clears_clipboard() {
        let mut app = app();
        let _ = app.open_search(SearchMode::Clipboard);
        app.popup = Some(Id::unique());
        app.search.set_clipboard(vec![ClipEntry {
            id: "1".into(),
            raw_line: "1\tsecret".into(),
            preview: "secret".into(),
            is_image: false,
        }]);
        let _ = app.show_osd(OsdKind::Volume {
            percent: 45,
            muted: false,
        });
        let _ = app.notifications.push(IncomingNotification {
            sender: Some(":1.42".into()),
            app_name: "Test".into(),
            replaces_id: 0,
            summary: "Hi".into(),
            body: String::new(),
            actions: vec![],
            urgency: Urgency::Normal,
            expire_timeout_ms: -1,
            icon: None,
        });
        app.notif_win = Some(Id::unique());
        assert!(app.popup.is_some());
        assert!(app.search_win.is_some());
        assert!(app.osd_win.is_some());
        assert!(app.notif_win.is_some());

        // Trigger Snip via IPC and verify all overlays close & pending capture waits for Closed acks
        let (tx1, mut rx1) = tokio::sync::oneshot::channel();
        let _ = app.handle_ipc(IpcRequest {
            command: ipc::Command::Snip,
            responder: ipc::Responder::from_sender(tx1),
        });
        assert_eq!(rx1.try_recv().ok().as_deref(), Some("ok"));
        assert!(app.popup.is_none());
        assert!(app.search_win.is_none());
        assert!(app.search.clipboard_is_empty());
        assert!(app.osd_win.is_none());
        assert!(app.notif_win.is_none());
        assert!(app.notifications.is_empty());
        assert!(app.capture.is_active());
        assert!(app.pending_capture.is_some());

        // Overlapping ColorPicker is rejected while Snip is active
        let (tx2, mut rx2) = tokio::sync::oneshot::channel();
        let _ = app.handle_ipc(IpcRequest {
            command: ipc::Command::ColorPicker,
            responder: ipc::Responder::from_sender(tx2),
        });
        assert_eq!(
            rx2.try_recv().ok().as_deref(),
            Some("err: capture already active")
        );
    }
}
#[cfg(test)]
mod lifecycle {
    use super::*;
    #[test]
    fn trailing_popup_resize_is_not_the_desktop() {
        let mut app = App::new(PathBuf::from("/tmp/zura-unit.sock")).0;
        let desktop = Id::unique();
        let old = Id::unique();
        let _ = app.update(Message::Resize(desktop, iced::Size::new(1920., 1080.)));
        app.popup = Some(old);
        let _ = app.close();
        let _ = app.update(Message::Resize(old, iced::Size::new(238., 170.)));
        assert_eq!(app.size, (1920, 1080));
    }
    #[test]
    fn retired_overlay_resize_cannot_become_desktop() {
        let mut app = App::new(PathBuf::from("/tmp/zura-unit.sock")).0;
        let _ = app.open_search(SearchMode::Apps);
        let search_id = app.search_win.unwrap();
        let _ = app.close_search();
        let _ = app.update(Message::Resize(search_id, iced::Size::new(560., 440.)));
        assert_eq!(app.desktop, None);
        assert_eq!(app.size, (1920, 1080));
    }
}
