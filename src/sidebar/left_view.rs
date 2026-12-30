use crate::{
    clock::ClockFace,
    sidebar::{
        model::{LeftPage, LeftSidebarState, SidebarSystemState},
        mpris::{MediaAction, MediaPlayer, PlaybackStatus, format_duration},
    },
    theme,
};
use iced::{
    Alignment, Border, Element, Fill, Padding,
    widget::{Space, button, column, container, progress_bar, row, scrollable, text},
};

pub struct LeftCallbacks<M> {
    pub on_page: fn(LeftPage) -> M,
    pub on_close: M,
    pub on_open_right: M,
    pub on_select_player: fn(usize) -> M,
    pub on_media_action: fn(String, MediaAction) -> M,
    pub on_refresh_media: M,
}

pub fn view<'a, M: Clone + 'a>(
    state: &'a LeftSidebarState,
    face: &'a ClockFace,
    system: &'a SidebarSystemState,
    unread_count: usize,
    dnd: bool,
    cb: LeftCallbacks<M>,
) -> Element<'a, M> {
    let header = top_bar(state.page(), cb.on_page, cb.on_close.clone());
    let body: Element<'a, M> = match state.page() {
        LeftPage::Home => home_page(state, face, system, unread_count, dnd, &cb),
        LeftPage::Media => media_page(state, &cb),
    };

    container(column![header, scrollable(body).height(Fill)].spacing(12))
        .padding(Padding::from(14))
        .width(Fill)
        .height(Fill)
        .style(theme::modal_surface)
        .into()
}

fn top_bar<'a, M: Clone + 'a>(
    active_page: LeftPage,
    on_page: fn(LeftPage) -> M,
    on_close: M,
) -> Element<'a, M> {
    let tabs = row([LeftPage::Home, LeftPage::Media].map(|page| {
        let active = active_page == page;
        button(text(page.label()).size(13))
            .padding([6, 14])
            .on_press(on_page(page))
            .style(move |_, status| {
                let bg = if active {
                    theme::ACCENT_BG
                } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    theme::LAYER3
                } else {
                    theme::LAYER2
                };
                button::Style {
                    background: Some(bg.into()),
                    text_color: if active {
                        theme::ACCENT_INK
                    } else {
                        theme::INK
                    },
                    border: Border::default().rounded(10),
                    ..Default::default()
                }
            })
            .into()
    }))
    .spacing(8);

    let close_btn = button(text("×").size(15))
        .padding([5, 10])
        .on_press(on_close)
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
            border: Border::default().rounded(10),
            ..Default::default()
        });

    row![tabs, Space::new().width(Fill), close_btn]
        .align_y(Alignment::Center)
        .into()
}

fn home_page<'a, M: Clone + 'a>(
    state: &'a LeftSidebarState,
    face: &'a ClockFace,
    system: &'a SidebarSystemState,
    unread_count: usize,
    dnd: bool,
    cb: &LeftCallbacks<M>,
) -> Element<'a, M> {
    let clock_card = container(
        column![
            text(&face.time).size(52).color(theme::INK),
            text(&face.date).size(12).color(theme::INK_SECONDARY),
            Space::new().height(8),
            text(format!("{} · Up {}", system.user_host, system.uptime))
                .size(12)
                .color(theme::INK_MUTED),
        ]
        .spacing(4),
    )
    .padding(Padding::from(16))
    .width(Fill)
    .style(card_box);

    let media_status = match state.active_player() {
        Some(player) => (
            player.status.label(),
            player.summary_line(),
            player.identity.clone(),
        ),
        None => (
            "Idle",
            "Nothing playing".to_string(),
            "Open Media tab for player controls".to_string(),
        ),
    };
    let media_card = button(
        column![
            row![
                text("Media").size(14).color(theme::INK),
                Space::new().width(Fill),
                text(media_status.0).size(12).color(theme::INK_MUTED),
            ]
            .align_y(Alignment::Center),
            text(media_status.1).size(13).color(theme::INK_SECONDARY),
            text(media_status.2).size(11).color(theme::INK_MUTED),
        ]
        .spacing(6),
    )
    .padding(Padding::from(14))
    .width(Fill)
    .on_press((cb.on_page)(LeftPage::Media))
    .style(clickable_card);

    let notif_label = if dnd {
        format!("{unread_count} · DND")
    } else {
        unread_count.to_string()
    };
    let vol_label = if system.audio_muted {
        format!("{}% (Muted)", system.volume_percent)
    } else {
        format!("{}%", system.volume_percent)
    };
    let bri_label = if system.brightness_available {
        format!("{}%", system.brightness_percent)
    } else {
        "Unavailable".into()
    };

    let status_card = container(
        column![
            row![
                text("System").size(14).color(theme::INK),
                Space::new().width(Fill),
                button(text("Quick Controls").size(12))
                    .padding([5, 10])
                    .on_press(cb.on_open_right.clone())
                    .style(subtle_pill),
            ]
            .align_y(Alignment::Center),
            kv_row("Network", system.network_subtitle()),
            kv_row("Bluetooth", &system.bluetooth_subtitle()),
            kv_row("Volume", &vol_label),
            kv_row("Brightness", &bri_label),
            kv_row("Notifications", &notif_label),
        ]
        .spacing(8),
    )
    .padding(Padding::from(14))
    .width(Fill)
    .style(card_box);

    column![clock_card, media_card, status_card]
        .spacing(10)
        .width(Fill)
        .into()
}

fn media_page<'a, M: Clone + 'a>(
    state: &'a LeftSidebarState,
    cb: &LeftCallbacks<M>,
) -> Element<'a, M> {
    let players = state.players();
    if players.is_empty() {
        return container(
            column![
                text("No active media player").size(15).color(theme::INK),
                text("Start an MPRIS player to control playback here.")
                    .size(12)
                    .color(theme::INK_MUTED),
                Space::new().height(6),
                button(text("Refresh").size(12))
                    .padding([7, 14])
                    .on_press(cb.on_refresh_media.clone())
                    .style(subtle_pill),
            ]
            .spacing(6),
        )
        .padding(Padding::from(18))
        .width(Fill)
        .style(card_box)
        .into();
    }

    let mut content = column![].spacing(10).width(Fill);
    if players.len() > 1 {
        let switcher = row(players.iter().enumerate().map(|(idx, player)| {
            let selected = idx == state.selected_player_index();
            let short_label: String = player.identity.chars().take(20).collect();
            button(text(short_label).size(12))
                .padding([5, 10])
                .on_press((cb.on_select_player)(idx))
                .style(move |_, status| {
                    let bg = if selected {
                        theme::ACCENT_BG
                    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        theme::LAYER3
                    } else {
                        theme::LAYER2
                    };
                    button::Style {
                        background: Some(bg.into()),
                        text_color: if selected {
                            theme::ACCENT_INK
                        } else {
                            theme::INK
                        },
                        border: Border::default().rounded(8),
                        ..Default::default()
                    }
                })
                .into()
        }))
        .spacing(6);
        content = content.push(
            scrollable(switcher)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::hidden(),
                ))
                .width(Fill),
        );
    }

    if let Some(player) = state.active_player() {
        content = content.push(player_card(player, cb));
    }
    content.into()
}

fn player_card<'a, M: Clone + 'a>(
    player: &'a MediaPlayer,
    cb: &LeftCallbacks<M>,
) -> Element<'a, M> {
    let title = if player.title.is_empty() {
        "Unknown track"
    } else {
        player.title.as_str()
    };
    let artist = if player.artist.is_empty() {
        "Unknown artist"
    } else {
        player.artist.as_str()
    };
    let play_label = if player.status == PlaybackStatus::Playing {
        "Pause"
    } else {
        "Play"
    };

    let mut card = column![
        row![
            text(&player.identity).size(12).color(theme::INK_MUTED),
            Space::new().width(Fill),
            text(player.status.label())
                .size(12)
                .color(theme::INK_SECONDARY),
        ]
        .align_y(Alignment::Center),
        Space::new().height(4),
        text(title).size(17).color(theme::INK),
        text(artist).size(13).color(theme::INK_SECONDARY),
    ]
    .spacing(4);

    if !player.album.is_empty() {
        card = card.push(text(&player.album).size(12).color(theme::INK_MUTED));
    }

    if player.length_us > 0 {
        let bar = progress_bar(0.0..=1.0, player.progress())
            .girth(6)
            .style(|_| progress_bar::Style {
                background: theme::LAYER3.into(),
                bar: theme::ACCENT_BG.into(),
                border: Border::default().rounded(4),
            });
        let times = row![
            text(format_duration(player.position_us))
                .size(11)
                .color(theme::INK_MUTED),
            Space::new().width(Fill),
            text(format_duration(player.length_us))
                .size(11)
                .color(theme::INK_MUTED),
        ];
        card = card.push(Space::new().height(8)).push(bar).push(times);
    }

    let bus_prev = player.bus_name.clone();
    let bus_play = player.bus_name.clone();
    let bus_next = player.bus_name.clone();
    let controls = row![
        button(text("Prev").size(13))
            .padding([8, 14])
            .on_press((cb.on_media_action)(bus_prev, MediaAction::Previous))
            .style(subtle_pill),
        button(text(play_label).size(13))
            .padding([8, 18])
            .on_press((cb.on_media_action)(bus_play, MediaAction::PlayPause))
            .style(|_, status| button::Style {
                background: Some(
                    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        theme::INK
                    } else {
                        theme::ACCENT_BG
                    }
                    .into(),
                ),
                text_color: theme::ACCENT_INK,
                border: Border::default().rounded(10),
                ..Default::default()
            }),
        button(text("Next").size(13))
            .padding([8, 14])
            .on_press((cb.on_media_action)(bus_next, MediaAction::Next))
            .style(subtle_pill),
        Space::new().width(Fill),
        button(text("Refresh").size(12))
            .padding([8, 10])
            .on_press(cb.on_refresh_media.clone())
            .style(subtle_pill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    card = card.push(Space::new().height(10)).push(controls);

    container(card)
        .padding(Padding::from(16))
        .width(Fill)
        .style(card_box)
        .into()
}

fn kv_row<'a, M: 'a>(label: &'a str, value: &str) -> Element<'a, M> {
    row![
        text(label).size(12).color(theme::INK_MUTED),
        Space::new().width(Fill),
        text(value.to_string()).size(12).color(theme::INK_SECONDARY),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn card_box(_: &iced::Theme) -> container::Style {
    container::Style::default()
        .background(theme::LAYER2)
        .border(Border {
            radius: 14.into(),
            width: 1.0,
            color: theme::OUTLINE,
        })
}

fn clickable_card(_: &iced::Theme, status: button::Status) -> button::Style {
    let bg = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        theme::LAYER3
    } else {
        theme::LAYER2
    };
    button::Style {
        background: Some(bg.into()),
        text_color: theme::INK,
        border: Border {
            radius: 14.into(),
            width: 1.0,
            color: theme::OUTLINE,
        },
        ..Default::default()
    }
}

fn subtle_pill(_: &iced::Theme, status: button::Status) -> button::Style {
    let bg = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        theme::LAYER4
    } else {
        theme::LAYER3
    };
    button::Style {
        background: Some(bg.into()),
        text_color: theme::INK,
        border: Border::default().rounded(10),
        ..Default::default()
    }
}
