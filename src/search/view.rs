use crate::search::model::{SearchMode, SearchResult, SearchState};
use crate::theme;
use iced::{
    Border, Element, Fill, Padding,
    widget::{Space, button, column, container, row, scrollable, text, text_input},
};

pub const INPUT_ID: &str = "zura-search-input";
pub const LIST_ID: &str = "zura-search-list";

pub struct Callbacks<M> {
    pub on_input: fn(String) -> M,
    pub on_submit: M,
    pub on_mode: fn(SearchMode) -> M,
    pub on_activate: fn(usize) -> M,
    pub on_delete: fn(usize) -> M,
}

pub fn view<'a, M: Clone + 'a>(state: &'a SearchState, cb: Callbacks<M>) -> Element<'a, M> {
    let tabs = row(
        [SearchMode::Apps, SearchMode::Clipboard, SearchMode::Emoji].map(|mode| {
            let active = state.mode() == mode;
            button(text(mode.label()).size(13))
                .padding([6, 12])
                .on_press((cb.on_mode)(mode))
                .style(move |_, status| {
                    let bg = if active {
                        theme::ACCENT_BG
                    } else if matches!(status, button::Status::Hovered) {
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
        }),
    )
    .spacing(8);

    let input = text_input(state.mode().placeholder(), state.query())
        .id(INPUT_ID)
        .on_input(cb.on_input)
        .on_submit(cb.on_submit)
        .padding([10, 14])
        .size(15)
        .style(|_, _| text_input::Style {
            background: theme::LAYER2.into(),
            border: Border {
                radius: 10.into(),
                width: 1.0,
                color: theme::OUTLINE,
            },
            icon: theme::INK_MUTED,
            placeholder: theme::INK_MUTED,
            value: theme::INK,
            selection: theme::LAYER4,
        });

    let results = state.filtered();
    let list: Element<'a, M> = if results.is_empty() {
        container(text("No matching items").size(14).color(theme::INK_MUTED))
            .padding([24, 12])
            .width(Fill)
            .into()
    } else {
        let rows = column(results.into_iter().enumerate().map(|(idx, item)| {
            let selected = idx == state.selected();
            result_row(idx, item, selected, cb.on_activate, cb.on_delete)
        }))
        .spacing(4);
        scrollable(rows).id(LIST_ID).height(Fill).into()
    };

    let hint = if state.mode() == SearchMode::Clipboard {
        "Up/Down select · Enter copy · Shift+Del remove · Tab switch · Esc close"
    } else {
        "Up/Down select · Enter activate · Tab switch · Esc close"
    };

    container(
        column![
            tabs,
            input,
            list,
            text(hint).size(11).color(theme::INK_MUTED)
        ]
        .spacing(10),
    )
    .padding(Padding::from(14))
    .width(Fill)
    .height(Fill)
    .style(theme::modal_surface)
    .into()
}

fn result_row<'a, M: Clone + 'a>(
    index: usize,
    item: SearchResult,
    selected: bool,
    on_activate: fn(usize) -> M,
    on_delete: fn(usize) -> M,
) -> Element<'a, M> {
    let fg = if selected {
        theme::ACCENT_INK
    } else {
        theme::INK
    };
    let sub = if selected {
        theme::LAYER4
    } else {
        theme::INK_SECONDARY
    };

    let (primary, secondary, show_delete) = match item {
        SearchResult::App(app) => (app.name, app.generic_name, false),
        SearchResult::Clip(clip) => {
            let badge = if clip.is_image { "Image" } else { "Text" };
            (clip.preview, badge.to_string(), true)
        }
        SearchResult::Emoji(emoji) => (
            format!("{}   {}", emoji.glyph, emoji.description),
            String::new(),
            false,
        ),
    };

    let mut content = row![text(primary).size(14).color(fg)].spacing(8);
    if !secondary.is_empty() {
        content = content
            .push(Space::new().width(Fill))
            .push(text(secondary).size(12).color(sub));
    }

    let main_btn = button(content)
        .padding([9, 12])
        .width(Fill)
        .on_press(on_activate(index))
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
                text_color: fg,
                border: Border::default().rounded(10),
                ..Default::default()
            }
        });

    if show_delete {
        let del = button(text("×").size(14))
            .padding([9, 11])
            .on_press(on_delete(index))
            .style(|_, status| button::Style {
                background: Some(
                    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        theme::ERROR
                    } else {
                        theme::LAYER2
                    }
                    .into(),
                ),
                text_color: theme::INK,
                border: Border::default().rounded(10),
                ..Default::default()
            });
        row![main_btn, del].spacing(6).into()
    } else {
        main_btn.into()
    }
}
