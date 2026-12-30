use crate::{App, Message};
use iced::{
    Border, Color, Element, Fill,
    widget::{Space, button, column, container, image, mouse_area, scrollable, text},
};
use zura_rice_rs::tray::{bus::Entry, model::TrayState};
fn surface(_: &iced::Theme) -> container::Style {
    container::Style::default()
        .background(iced::color!(0x101010))
        .border(Border {
            radius: 14.into(),
            width: 1.,
            color: iced::color!(0x333333),
        })
}
pub fn bar(app: &App) -> Element<'_, Message> {
    let inner: Element<'_, Message> = if app.state == TrayState::Hidden || app.items.is_empty() {
        Space::new().into()
    } else {
        let icons = column(app.items.iter().enumerate().map(|(index, item)| {
            let icon: Element<'_, Message> = match item.icon.clone() {
                Some(img) => image(img).width(24).height(24).into(),
                None => text(item.name.chars().next().unwrap_or('?').to_string())
                    .size(18)
                    .into(),
            };
            mouse_area(container(icon).center_x(44).center_y(40))
                .on_press(Message::Primary(index))
                .on_right_press(Message::Menu(index))
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
        }));
        container(icons).padding([5, 1]).style(surface).into()
    };
    mouse_area(
        container(inner)
            .width(Fill)
            .height(Fill)
            .align_y(iced::alignment::Vertical::Bottom),
    )
    .on_enter(Message::Enter)
    .on_exit(Message::Leave)
    .into()
}
pub fn level<'a>(mut entries: &'a [Entry], path: &[i32]) -> Option<&'a [Entry]> {
    for id in path {
        entries = &entries.iter().find(|e| e.enabled && e.id == *id)?.children;
    }
    Some(entries)
}
pub fn menu(app: &App) -> Element<'_, Message> {
    let Some(t) = &app.target else {
        return Space::new().into();
    };
    let mut rows = column![].spacing(2);
    if !app.path.is_empty() {
        rows = rows.push(
            button("‹  Back")
                .on_press(Message::Back)
                .style(button::text),
        );
    }
    let entries = level(&t.entries, &app.path).unwrap_or_default();
    for entry in entries {
        if entry.separator {
            rows = rows.push(iced::widget::rule::horizontal(1));
            continue;
        }
        let label = format!(
            "{}{}{}",
            if entry.checked { "✓  " } else { "" },
            entry.label,
            if !entry.submenu { "" } else { "  ›" }
        );
        let msg = Message::Choose(app.revision, entry.id);
        rows = rows.push(
            button(text(label).size(14))
                .padding([8, 12])
                .width(Fill)
                .on_press_maybe(entry.enabled.then_some(msg))
                .style(|_, status| {
                    let mut style = button::Style {
                        border: Border::default().rounded(8),
                        text_color: Color::WHITE,
                        ..Default::default()
                    };
                    if status == button::Status::Disabled {
                        style.text_color = iced::color!(0x9d9d9d);
                    }
                    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        style.background = Some(iced::color!(0x353535).into());
                    }
                    style
                }),
        );
    }
    mouse_area(
        container(scrollable(rows))
            .padding(8)
            .width(Fill)
            .height(Fill)
            .style(surface),
    )
    .on_enter(Message::PopupEnter)
    .on_exit(Message::PopupLeave)
    .into()
}
