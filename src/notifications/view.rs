use crate::notifications::model::{Notification, Urgency};
use crate::theme;
use iced::{
    Border, Element, Fill, Padding,
    widget::{Space, button, column, container, image, row, scrollable, text},
};

pub fn view<'a, M: Clone + 'a>(
    items: &'a [Notification],
    on_dismiss: fn(u32) -> M,
    on_action: fn(u32, String) -> M,
) -> Element<'a, M> {
    let cards = column(items.iter().map(|n| card(n, on_dismiss, on_action))).spacing(8);

    container(scrollable(cards).height(Fill))
        .padding(Padding::from(8))
        .width(Fill)
        .height(Fill)
        .into()
}

fn card<'a, M: Clone + 'a>(
    item: &'a Notification,
    on_dismiss: fn(u32) -> M,
    on_action: fn(u32, String) -> M,
) -> Element<'a, M> {
    let critical = item.urgency == Urgency::Critical;
    let app_label = if item.app_name.is_empty() {
        "Notification"
    } else {
        item.app_name.as_str()
    };

    let close_btn = button(text("×").size(14))
        .padding([2, 8])
        .on_press(on_dismiss(item.id))
        .style(|_, status| button::Style {
            background: Some(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    theme::LAYER3
                } else {
                    theme::LAYER2
                }
                .into(),
            ),
            text_color: theme::INK_SECONDARY,
            border: Border::default().rounded(8),
            ..Default::default()
        });

    let header = row![
        text(app_label).size(11).color(if critical {
            theme::ERROR
        } else {
            theme::INK_MUTED
        }),
        Space::new().width(Fill),
        close_btn
    ]
    .align_y(iced::Alignment::Center);

    let mut content = column![header, text(&item.summary).size(14).color(theme::INK)].spacing(4);

    if !item.body.is_empty() {
        content = content.push(text(&item.body).size(12).color(theme::INK_SECONDARY));
    }

    if !item.actions.is_empty() {
        let btns = row(item.actions.iter().take(3).map(|(key, label)| {
            button(text(label).size(12))
                .padding([5, 10])
                .on_press(on_action(item.id, key.clone()))
                .style(|_, status| button::Style {
                    background: Some(
                        if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                            theme::ACCENT_BG
                        } else {
                            theme::LAYER3
                        }
                        .into(),
                    ),
                    text_color: if matches!(
                        status,
                        button::Status::Hovered | button::Status::Pressed
                    ) {
                        theme::ACCENT_INK
                    } else {
                        theme::INK
                    },
                    border: Border::default().rounded(8),
                    ..Default::default()
                })
                .into()
        }))
        .spacing(6);
        content = content.push(Space::new().height(4)).push(btns);
    }

    let body: Element<'a, M> = if let Some(handle) = &item.icon {
        row![
            image(handle.clone()).width(36).height(36),
            content.width(Fill)
        ]
        .spacing(10)
        .into()
    } else {
        content.width(Fill).into()
    };

    container(body)
        .padding([10, 12])
        .width(Fill)
        .style(theme::card_surface(critical))
        .into()
}
