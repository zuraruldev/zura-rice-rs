#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub enum TrayState {
    #[default]
    Hidden,
    Bar,
    Menu(u64),
}
pub enum Event {
    Enter(bool),
    Leave,
    Open(u64),
    Dismiss,
    Select {
        revision: u64,
        id: i32,
        enabled: bool,
    },
}
#[derive(PartialEq, Debug)]
pub enum Effect {
    None,
    Click(i32),
}
impl TrayState {
    pub fn input_width(&self) -> u32 {
        if *self == Self::Hidden { 2 } else { 48 }
    }
    pub fn transition(&self, event: Event) -> (Self, Effect) {
        match (self, event) {
            (Self::Hidden, Event::Enter(true)) => (Self::Bar, Effect::None),
            (Self::Bar, Event::Leave) | (_, Event::Dismiss) => (Self::Hidden, Effect::None),
            (Self::Bar, Event::Open(rev)) => (Self::Menu(rev), Effect::None),
            (
                Self::Menu(active),
                Event::Select {
                    revision,
                    id,
                    enabled: true,
                },
            ) if *active == revision => (Self::Hidden, Effect::Click(id)),
            _ => (*self, Effect::None),
        }
    }
}
