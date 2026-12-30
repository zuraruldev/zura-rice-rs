mod desktop;
mod panel;
use iced::{
    Element, Subscription, Task,
    widget::image::Handle,
    window::{self, Id},
};
use iced_layershell::{
    actions::IcedNewPopupSettings,
    build_pattern::daemon,
    reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings},
    settings::{LayerShellSettings, Settings},
    to_layer_message,
};
use zura_rice_rs::{
    clock::{self, ClockFace},
    config::Config,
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
}
struct App {
    size: (u32, u32),
    config: Config,
    face: ClockFace,
    wallpaper: Option<Handle>,
    generation: u64,
    desktop: Option<Id>,
    bar: Id,
    popup: Option<Id>,
    items: Vec<Item>,
    state: TrayState,
    target: Option<Target>,
    path: Vec<i32>,
    revision: u64,
    pointer_epoch: u64,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Session::preflight()?;
    iced_layershell::disable_clipboard();
    eprintln!("renderer: {}", std::any::type_name::<iced::Renderer>());
    daemon(
        App::new,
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
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signals) => {
                signals.recv().await;
            }
            Err(err) => eprintln!("signal setup: {err}"),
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
    fn new() -> (Self, Task<Message>) {
        let bar = Id::unique();
        let app = Self {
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
            items: vec![],
            state: TrayState::Hidden,
            target: None,
            path: vec![],
            revision: 0,
            pointer_epoch: 0,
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
        let mut app = app;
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
            iced::event::listen_with(|event, _, id| match event {
                IcedEvent::Keyboard(KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Dismiss),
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
    fn close(&mut self) -> Task<Message> {
        self.pointer_epoch += 1;
        self.target = None;
        self.path.clear();
        let remove = self
            .popup
            .take()
            .map_or_else(Task::none, |id| Task::done(Message::RemoveWindow(id)));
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
            Message::Resize(id, size)
                if id != self.bar
                    && Some(id) != self.popup
                    && self.desktop.is_none_or(|desktop| desktop == id) =>
            {
                self.desktop = Some(id);
                let size = (size.width as u32, size.height as u32);
                if size != self.size && size.0 > 0 && size.1 > 0 {
                    self.size = size;
                    return Task::batch([self.close(), self.load()]);
                }
            }
            Message::Exit => return iced::exit(),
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
            Message::Dismiss => return self.close(),
            Message::Closed(id) if self.popup == Some(id) => {
                self.popup = None;
                return self.close();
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
    fn app() -> App {
        App::new().0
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
}
#[cfg(test)]
mod lifecycle {
    use super::*;
    #[test]
    fn trailing_popup_resize_is_not_the_desktop() {
        let mut app = App::new().0;
        let desktop = Id::unique();
        let old = Id::unique();
        let _ = app.update(Message::Resize(desktop, iced::Size::new(1920., 1080.)));
        app.popup = Some(old);
        let _ = app.close();
        let _ = app.update(Message::Resize(old, iced::Size::new(238., 170.)));
        assert_eq!(app.size, (1920, 1080));
    }
}
