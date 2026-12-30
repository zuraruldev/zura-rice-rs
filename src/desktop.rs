use crate::{App, Message};
use iced::{
    Color, Element, Fill, Font, Padding, font,
    widget::{Space, column, container, image, row, stack, text},
};
use zura_rice_rs::clock::clamp_position;
const INK: Color = iced::color!(0xf5f5f5);
const DATE: Color = iced::color!(0xb3b3b3);
fn block<'a>(width: f32, color: Color) -> Element<'a, Message> {
    container(Space::new())
        .width(width)
        .height(1)
        .style(move |_| container::Style::default().background(color))
        .into()
}
fn clock(app: &App) -> Element<'_, Message> {
    let face = &app.face;
    let time_font = Font {
        weight: font::Weight::Light,
        ..Font::with_name("Space Grotesk")
    };
    let mono = Font {
        weight: font::Weight::Medium,
        ..Font::with_name("JetBrainsMono Nerd Font")
    };
    let numbers = row(face.time.chars().map(|c| {
        let w = if c == ':' { 20. } else { 48. };
        container(
            text(c.to_string())
                .font(time_font)
                .size(92)
                .line_height(text::LineHeight::Absolute(iced::Pixels(120.0)))
                .color(INK)
                .shaping(text::Shaping::Advanced),
        )
        .center_x(w)
        .into()
    }));
    let line = row![block(28., INK), block(184., iced::color!(0x8a8a8a))];
    let date = row(face
        .date
        .chars()
        .map(|c| text(c.to_string()).font(mono).color(DATE).size(13).into()))
    .spacing(3.2);
    let (x, y) = clamp_position(app.config.clock_position, (212, 150), app.size);
    container(column![
        numbers,
        Space::new().height(8),
        line,
        Space::new().height(12),
        date
    ])
    .padding(Padding {
        left: x as f32,
        top: y as f32,
        ..Padding::ZERO
    })
    .into()
}
pub fn view(app: &App) -> Element<'_, Message> {
    let base: Element<'_, Message> = match &app.wallpaper {
        Some(handle) => image(handle.clone())
            .width(Fill)
            .height(Fill)
            .content_fit(iced::ContentFit::Cover)
            .into(),
        None => Space::new().width(Fill).height(Fill).into(),
    };
    container(stack![base, clock(app)])
        .width(Fill)
        .height(Fill)
        .style(|_| container::Style::default().background(Color::BLACK))
        .into()
}
