use crate::{
    notifications::model::{Notification, NotificationStore, Urgency},
    sidebar::{
        calendar::{CalendarMonth, WEEKDAY_HEADERS},
        model::{QuickToggleId, RightSidebarState, SidebarSystemState, enabled_toggles},
    },
    theme,
};
use chrono::NaiveDate;
use iced::{
    Alignment, Border, Element, Fill, Padding,
    widget::{Space, button, column, container, row, scrollable, slider, text},
};

pub struct RightCallbacks<M> {
    pub on_settings: M,
    pub on_session: M,
    pub on_reload: M,
    pub on_close: M,
    pub on_toggle: fn(QuickToggleId) -> M,
    pub on_brightness_change: fn(u8) -> M,
    pub on_brightness_release: M,
    pub on_volume_change: fn(u8) -> M,
    pub on_volume_release: M,
    pub on_volume_mute: M,
    pub on_toggle_dnd: M,
    pub on_clear_notifications: M,
    pub on_dismiss_notification: fn(u32) -> M,
    pub on_prev_month: M,
    pub on_next_month: M,
    pub on_today_month: M,
}

pub fn view<'a, M: Clone + 'a>(
    state: &'a RightSidebarState,
    notifications: &'a NotificationStore,
    show_audio_toggle: bool,
    show_game_mode_toggle: bool,
    cb: RightCallbacks<M>,
) -> Element<'a, M> {
    let header = header_card(&state.system, &cb);
    let toggles = quick_toggles_card(
        &state.system,
        show_audio_toggle,
        show_game_mode_toggle,
        cb.on_toggle,
    );
    let sliders = sliders_card(&state.system, &cb);
    let notif_center = notification_center_card(notifications, &cb);
    let calendar = calendar_card(state.calendar, state.today, &cb);

    container(
        column![header, toggles, sliders, notif_center, calendar]
            .spacing(10)
            .width(Fill)
            .height(Fill),
    )
    .padding(Padding::from(12))
    .width(Fill)
    .height(Fill)
    .style(theme::modal_surface)
    .into()
}

fn header_card<'a, M: Clone + 'a>(
    system: &'a SidebarSystemState,
    cb: &RightCallbacks<M>,
) -> Element<'a, M> {
    let info = column![
        text(&system.user_host).size(14).color(theme::INK),
        text(format!("Up · {}", system.uptime))
            .size(11)
            .color(theme::INK_MUTED),
    ]
    .spacing(2);

    let reload_btn = button(text("Reload").size(12))
        .padding([5, 10])
        .on_press(cb.on_reload.clone())
        .style(subtle_btn);

    let close_btn = button(text("×").size(14))
        .padding([5, 10])
        .on_press(cb.on_close.clone())
        .style(subtle_btn);

    let link = |label, action| {
        button(text(label).size(12))
            .padding([5, 7])
            .on_press(action)
            .style(subtle_btn)
    };
    container(
        row![
            container(info).width(Fill).height(36).clip(true),
            link("Settings", cb.on_settings.clone()),
            link("Session", cb.on_session.clone()),
            reload_btn,
            close_btn
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([10, 12])
    .width(Fill)
    .style(section_card)
    .into()
}

fn quick_toggles_card<'a, M: Clone + 'a>(
    system: &'a SidebarSystemState,
    show_audio: bool,
    show_game_mode: bool,
    on_toggle: fn(QuickToggleId) -> M,
) -> Element<'a, M> {
    let ids = enabled_toggles(show_audio, show_game_mode);
    let mut rows = column![].spacing(6).width(Fill);
    for pair in ids.chunks(2) {
        let mut line = row![].spacing(6).width(Fill);
        for &id in pair {
            line = line.push(toggle_tile(id, system, on_toggle));
        }
        rows = rows.push(line);
    }
    container(rows)
        .padding(Padding::from(8))
        .width(Fill)
        .style(section_card)
        .into()
}

fn toggle_tile<'a, M: Clone + 'a>(
    id: QuickToggleId,
    system: &'a SidebarSystemState,
    on_toggle: fn(QuickToggleId) -> M,
) -> Element<'a, M> {
    let (title, subtitle, active) = match id {
        QuickToggleId::Wifi => (
            "Internet",
            system.network_subtitle().to_string(),
            system.wifi_enabled,
        ),
        QuickToggleId::Bluetooth => (
            "Bluetooth",
            system.bluetooth_subtitle(),
            system.bluetooth_powered,
        ),
        QuickToggleId::Caffeine => (
            "Caffeine",
            if system.caffeine_active {
                "Active".into()
            } else {
                "Off".into()
            },
            system.caffeine_active,
        ),
        QuickToggleId::Mic => (
            "Mic",
            system.mic_subtitle().to_string(),
            system.mic_available && !system.mic_muted,
        ),
        QuickToggleId::NightLight => (
            "Night Light",
            if system.night_light_active {
                "Active".into()
            } else {
                "Inactive".into()
            },
            system.night_light_active,
        ),
        QuickToggleId::ColorPicker => ("Color Picker", "Pick hex".into(), false),
        QuickToggleId::Snip => ("Screen Snip", "Capture area".into(), false),
        QuickToggleId::AudioOutput => (
            "Audio",
            if system.audio_muted {
                "Muted".into()
            } else {
                "Unmuted".into()
            },
            !system.audio_muted,
        ),
        QuickToggleId::GameMode => (
            "Game Mode",
            if system.game_mode_active {
                "On".into()
            } else {
                "Off".into()
            },
            system.game_mode_active,
        ),
    };

    let fg = if active {
        theme::ACCENT_INK
    } else {
        theme::INK
    };
    let sub = if active {
        theme::LAYER4
    } else {
        theme::INK_MUTED
    };

    let disabled = id == QuickToggleId::Mic && !system.mic_available;
    let btn = button(
        column![
            text(title).size(13).color(fg),
            text(subtitle).size(11).color(sub),
        ]
        .spacing(2),
    )
    .padding([8, 12])
    .width(Fill);
    let btn = if disabled {
        btn
    } else {
        btn.on_press(on_toggle(id))
    };
    btn.style(move |_, status| {
        let bg = if active {
            if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                theme::INK
            } else {
                theme::ACCENT_BG
            }
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            theme::LAYER3
        } else {
            theme::LAYER2
        };
        button::Style {
            background: Some(bg.into()),
            text_color: fg,
            border: Border::default().rounded(12),
            ..Default::default()
        }
    })
    .into()
}

fn sliders_card<'a, M: Clone + 'a>(
    system: &'a SidebarSystemState,
    cb: &RightCallbacks<M>,
) -> Element<'a, M> {
    let bri_control: Element<'a, M> = if system.brightness_available {
        slider(
            1..=100,
            system.brightness_percent.clamp(1, 100),
            cb.on_brightness_change,
        )
        .on_release(cb.on_brightness_release.clone())
        .width(Fill)
        .style(oled_slider(false))
        .into()
    } else {
        text("Backlight unavailable")
            .size(12)
            .color(theme::INK_MUTED)
            .width(Fill)
            .into()
    };
    let bri_row = row![
        text("BRI").size(11).color(theme::INK_MUTED).width(36),
        bri_control,
        text(if system.brightness_available {
            format!("{}%", system.brightness_percent)
        } else {
            "—".into()
        })
        .size(12)
        .color(theme::INK_SECONDARY)
        .width(38),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mute_label = if system.audio_muted { "MUTE" } else { "VOL" };
    let muted = system.audio_muted;
    let vol_btn = button(text(mute_label).size(11).color(if muted {
        theme::ERROR
    } else {
        theme::INK_SECONDARY
    }))
    .padding([3, 6])
    .width(42)
    .on_press(cb.on_volume_mute.clone())
    .style(subtle_btn);

    let vol_row = row![
        vol_btn,
        slider(0..=150, system.volume_percent.min(150), cb.on_volume_change)
            .on_release(cb.on_volume_release.clone())
            .width(Fill)
            .style(oled_slider(muted)),
        text(format!("{}%", system.volume_percent))
            .size(12)
            .color(if muted {
                theme::ERROR
            } else {
                theme::INK_SECONDARY
            })
            .width(38),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    container(column![bri_row, vol_row].spacing(8))
        .padding([10, 12])
        .width(Fill)
        .style(section_card)
        .into()
}

fn notification_center_card<'a, M: Clone + 'a>(
    store: &'a NotificationStore,
    cb: &RightCallbacks<M>,
) -> Element<'a, M> {
    let history = store.history();
    let dnd = store.is_dnd();
    let count_text = match history.len() {
        0 => "0 notifications".into(),
        1 => "1 notification".into(),
        n => format!("{n} notifications"),
    };

    let dnd_btn = button(text(if dnd { "DND On" } else { "DND" }).size(11))
        .padding([4, 9])
        .on_press(cb.on_toggle_dnd.clone())
        .style(move |_, status| {
            let bg = if dnd {
                theme::ACCENT_BG
            } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                theme::LAYER3
            } else {
                theme::LAYER2
            };
            button::Style {
                background: Some(bg.into()),
                text_color: if dnd { theme::ACCENT_INK } else { theme::INK },
                border: Border::default().rounded(8),
                ..Default::default()
            }
        });

    let mut top = row![
        text(count_text).size(12).color(theme::INK_SECONDARY),
        Space::new().width(Fill),
        dnd_btn,
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if !history.is_empty() {
        top = top.push(
            button(text("Clear").size(11))
                .padding([4, 9])
                .on_press(cb.on_clear_notifications.clone())
                .style(subtle_btn),
        );
    }

    let list: Element<'a, M> = if history.is_empty() {
        container(
            column![
                text(if dnd {
                    "Do Not Disturb active"
                } else {
                    "No notifications"
                })
                .size(13)
                .color(theme::INK_MUTED),
            ]
            .align_x(Alignment::Center),
        )
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .into()
    } else {
        let rows = column(
            history
                .iter()
                .map(|n| history_item(n, cb.on_dismiss_notification)),
        )
        .spacing(6);
        scrollable(rows).height(Fill).into()
    };

    container(column![top, list].spacing(8).height(Fill))
        .padding([10, 12])
        .width(Fill)
        .height(Fill)
        .style(section_card)
        .into()
}

fn history_item<'a, M: Clone + 'a>(
    item: &'a Notification,
    on_dismiss: fn(u32) -> M,
) -> Element<'a, M> {
    let critical = item.urgency == Urgency::Critical;
    let app_label = if item.app_name.is_empty() {
        "Notification"
    } else {
        item.app_name.as_str()
    };
    let head = row![
        text(app_label).size(11).color(if critical {
            theme::ERROR
        } else {
            theme::INK_MUTED
        }),
        Space::new().width(Fill),
        button(text("×").size(12))
            .padding([1, 6])
            .on_press(on_dismiss(item.id))
            .style(subtle_btn),
    ]
    .align_y(Alignment::Center);

    let mut body = column![head, text(&item.summary).size(13).color(theme::INK)].spacing(2);
    if !item.body.is_empty() {
        body = body.push(text(&item.body).size(11).color(theme::INK_SECONDARY));
    }

    container(body)
        .padding([8, 10])
        .width(Fill)
        .style(move |_| {
            container::Style::default()
                .background(theme::LAYER2)
                .border(Border {
                    radius: 10.into(),
                    width: 1.0,
                    color: if critical {
                        theme::ERROR
                    } else {
                        theme::OUTLINE
                    },
                })
        })
        .into()
}

fn calendar_card<'a, M: Clone + 'a>(
    month: CalendarMonth,
    today: NaiveDate,
    cb: &RightCallbacks<M>,
) -> Element<'a, M> {
    let mut header = row![
        text(month.title()).size(14).color(theme::INK),
        Space::new().width(Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if !month.is_current(today) {
        header = header.push(
            button(text("Today").size(11))
                .padding([3, 8])
                .on_press(cb.on_today_month.clone())
                .style(subtle_btn),
        );
    }

    header = header
        .push(
            button(text("<").size(12))
                .padding([3, 8])
                .on_press(cb.on_prev_month.clone())
                .style(subtle_btn),
        )
        .push(
            button(text(">").size(12))
                .padding([3, 8])
                .on_press(cb.on_next_month.clone())
                .style(subtle_btn),
        );

    let day_names = row(WEEKDAY_HEADERS.iter().map(|d| {
        container(text(*d).size(11).color(theme::INK_MUTED))
            .width(Fill)
            .center_x(Fill)
            .into()
    }))
    .spacing(2);

    let weeks = month.weeks(today);
    let grid = column(weeks.iter().map(|week| {
        row(week.iter().map(|cell| {
            let fg = if cell.is_today {
                theme::ACCENT_INK
            } else if cell.in_month {
                theme::INK
            } else {
                theme::INK_MUTED
            };
            let cell_box = container(text(cell.day.to_string()).size(12).color(fg))
                .width(Fill)
                .padding([4, 0])
                .center_x(Fill);
            if cell.is_today {
                cell_box
                    .style(|_| {
                        container::Style::default()
                            .background(theme::ACCENT_BG)
                            .border(Border::default().rounded(10))
                    })
                    .into()
            } else {
                cell_box.into()
            }
        }))
        .spacing(2)
        .into()
    }))
    .spacing(2);

    container(column![header, day_names, grid].spacing(6))
        .padding([10, 12])
        .width(Fill)
        .style(section_card)
        .into()
}

fn section_card(_: &iced::Theme) -> container::Style {
    container::Style::default()
        .background(theme::LAYER1)
        .border(Border {
            radius: 14.into(),
            width: 1.0,
            color: theme::OUTLINE,
        })
}

fn subtle_btn(_: &iced::Theme, status: button::Status) -> button::Style {
    let bg = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        theme::LAYER3
    } else {
        theme::LAYER2
    };
    button::Style {
        background: Some(bg.into()),
        text_color: theme::INK,
        border: Border::default().rounded(8),
        ..Default::default()
    }
}

fn oled_slider(muted: bool) -> impl Fn(&iced::Theme, slider::Status) -> slider::Style {
    move |_, status| {
        let fill = if muted {
            theme::ERROR
        } else {
            theme::ACCENT_BG
        };
        let handle_color = if matches!(status, slider::Status::Hovered | slider::Status::Dragged) {
            theme::INK
        } else {
            fill
        };
        slider::Style {
            rail: slider::Rail {
                backgrounds: (fill.into(), theme::LAYER3.into()),
                width: 6.0,
                border: Border::default().rounded(3),
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: 7.0 },
                background: handle_color.into(),
                border_width: 1.0,
                border_color: theme::CANVAS,
            },
        }
    }
}
