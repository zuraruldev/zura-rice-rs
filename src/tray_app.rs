use crate::{App, Message, panel};
use iced::{Task, window::Id};
use iced_layershell::{actions::IcedNewPopupSettings, reexport::KeyboardInteractivity};
use zura_rice_rs::tray::{
    bus::{self, Action, Item, Target},
    model::{Effect, Event, TrayState},
};

impl App {
    pub(crate) fn edge(&mut self, event: Event) -> Task<Message> {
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
        self.popup_entered = false;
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

    pub(crate) fn open(&mut self, index: usize) -> Task<Message> {
        if self.capture.is_active() {
            return Task::none();
        }
        let Some(item) = self.items.get(index) else {
            return Task::none();
        };
        if self.state != TrayState::Bar || item.target.menu.is_none() {
            return Task::none();
        }
        let target = item.target.clone();
        let close_others = Task::batch([
            self.close_settings(),
            self.close_search(),
            self.close_left_sidebar(),
            self.close_right_sidebar(),
        ]);
        self.revision += 1;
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
        self.popup_entered = false;
        Task::batch([
            close_others,
            self.edge(Event::Open(self.revision)),
            Task::done(Message::KeyboardInteractivityChange {
                id: self.bar,
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
            }),
            Task::done(Message::NewPopUp { settings, id }),
            send_tray(target, Action::Show(0)),
        ])
    }

    pub(crate) fn choose(&mut self, revision: u64, id: i32) -> Task<Message> {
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
            return send_tray(target, Action::Show(id));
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
            Effect::Click(i) => Task::batch([self.close(), send_tray(target, Action::Click(i))]),
            _ => Task::none(),
        }
    }

    pub(crate) fn items(&mut self, items: Vec<Item>) -> Task<Message> {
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
}

pub(crate) fn send_tray(target: Target, action: Action) -> Task<Message> {
    Task::perform(bus::activate(target, action), Message::Sent)
}
