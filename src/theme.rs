use iced::{Border, Color, Theme, widget::container};

pub const CANVAS: Color = iced::color!(0x000000);
pub const LAYER1: Color = iced::color!(0x0a0a0a);
pub const LAYER2: Color = iced::color!(0x121212);
pub const LAYER3: Color = iced::color!(0x1a1a1a);
pub const LAYER4: Color = iced::color!(0x222222);
pub const INK: Color = iced::color!(0xf5f5f5);
pub const INK_SECONDARY: Color = iced::color!(0xb3b3b3);
pub const INK_MUTED: Color = iced::color!(0x8a8a8a);
pub const OUTLINE: Color = iced::color!(0x333333);
pub const ACCENT_BG: Color = iced::color!(0xebebeb);
pub const ACCENT_INK: Color = iced::color!(0x000000);
pub const ERROR: Color = iced::color!(0xff6b6b);
pub const SUCCESS: Color = iced::color!(0x7ce38b);

pub fn modal_surface(_: &Theme) -> container::Style {
    container::Style::default()
        .background(LAYER1)
        .border(Border {
            radius: 16.into(),
            width: 1.0,
            color: OUTLINE,
        })
}

pub fn pill_surface(_: &Theme) -> container::Style {
    container::Style::default()
        .background(LAYER1)
        .border(Border {
            radius: 28.into(),
            width: 1.0,
            color: OUTLINE,
        })
}

pub fn card_surface(critical: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        container::Style::default()
            .background(LAYER1)
            .border(Border {
                radius: 14.into(),
                width: 1.0,
                color: if critical { ERROR } else { OUTLINE },
            })
    }
}
