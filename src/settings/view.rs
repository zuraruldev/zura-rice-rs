use super::{Input, Page, Panel, power::Action};
use crate::{App, Message};
use iced::{
    Alignment, Border, Element, Fill,
    widget::{Space, button, column, container, image, row, text},
};
use zura_rice_rs::{sidebar::mpris::sanitize_display_text, theme};

fn control<'a>(
    panel: &Panel,
    label: impl Into<String>,
    active: bool,
    input: Input,
) -> iced::widget::Button<'a, Message> {
    button(text(label.into()).size(15))
        .padding([10, 15])
        .on_press(Message::SettingsInput(panel.id, input))
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let active = active && status != button::Status::Disabled;
            let color = match (active, hovered) {
                (true, _) => theme::ACCENT_BG,
                (false, true) => theme::LAYER4,
                _ => theme::LAYER2,
            };
            button::Style {
                background: Some(color.into()),
                text_color: if active { theme::CANVAS } else { theme::INK },
                border: Border {
                    radius: 10.into(),
                    width: if hovered { 1.5 } else { 0. },
                    color: theme::INK_MUTED,
                },
                ..Default::default()
            }
        })
}

impl Panel {
    pub(crate) fn view<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let tabs = row(Page::ALL
            .map(|page| control(self, page.label(), page == self.page, Input::Page(page)).into()))
        .spacing(6);
        let header = row![
            text("Settings").size(25).color(theme::INK),
            Space::new().width(Fill),
            tabs,
            Space::new().width(18),
            control(self, "Close", false, Input::Close)
        ]
        .align_y(Alignment::Center);
        let body = match self.page {
            Page::Wallpaper => self.wallpaper(app),
            Page::Sidebar => self.sidebar(app),
            Page::Session => self.session(),
        };
        let hint = if app.saving_settings {
            "Saving…"
        } else if self.pending.is_some() {
            "Left / Right   Choose     Enter   Select     Esc   Cancel"
        } else {
            "Tab   Switch page     Up / Down   Select     Enter   Apply     Esc   Close"
        };
        let footer =
            text(self.notice().unwrap_or(hint))
                .size(13)
                .color(if self.notice().is_some() {
                    theme::ERROR
                } else {
                    theme::INK_SECONDARY
                });
        container(column![header, container(body).center_y(Fill).width(Fill), footer].spacing(16))
            .padding(26)
            .width(Fill)
            .height(Fill)
            .style(theme::modal_surface)
            .into()
    }
    fn wallpaper<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let handle = if self.selected == 0 {
            app.wallpaper.as_ref()
        } else {
            self.preview.as_ref()
        };
        let preview: Element<'_, Message> = match handle {
            Some(handle) => image(handle.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(iced::ContentFit::Cover)
                .into(),
            None => text(if self.preview_task.is_some() {
                "Loading…"
            } else if self.selected > 1 {
                "Preview unavailable"
            } else {
                "Solid black"
            })
            .color(theme::INK_SECONDARY)
            .into(),
        };
        let frame = container(preview)
            .center_x(384)
            .center_y(216)
            .style(|_| container::Style::default().background(theme::CANVAS));
        let mut apply = control(
            self,
            if self.selected == 0 {
                "Keep current"
            } else {
                "Apply wallpaper"
            },
            true,
            Input::Activate,
        );
        if self.selected > 1 && self.preview.is_none() {
            apply = apply.on_press_maybe(None);
        }
        let left = column![frame, apply].spacing(16);
        let start = self.selected / 5 * 5;
        let mut choices = column![text("Desktop background").size(19).color(theme::INK)].spacing(7);
        for i in start..(start + 5).min(self.count()) {
            let label = match i {
                0 => "Current wallpaper".to_owned(),
                1 => "Solid black".to_owned(),
                _ => sanitize_display_text(
                    &self.files[i - 2]
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    23,
                ),
            };
            choices = choices
                .push(control(self, label, self.selected == i, Input::Choose(i)).width(Fill));
        }
        if self.count() > 5 {
            choices = choices.push(
                row![
                    control(
                        self,
                        "Previous",
                        false,
                        Input::Choose(if start == 0 {
                            (self.count() - 1) / 5 * 5
                        } else {
                            start - 5
                        })
                    ),
                    control(
                        self,
                        "Next",
                        false,
                        Input::Choose(if start + 5 >= self.count() {
                            0
                        } else {
                            start + 5
                        })
                    )
                ]
                .spacing(8),
            );
        }
        row![left, choices.width(Fill)]
            .spacing(24)
            .align_y(Alignment::Center)
            .into()
    }
    fn sidebar<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let mut body = column![
            text("Right sidebar").size(24).color(theme::INK),
            text("Choose which extra controls appear beside the seven defaults.")
                .size(15)
                .color(theme::INK_SECONDARY)
        ]
        .spacing(14);
        for (i, (name, enabled)) in [
            ("Audio output", app.config.show_audio_toggle),
            ("Game mode", app.config.show_game_mode_toggle),
        ]
        .into_iter()
        .enumerate()
        {
            let state = if enabled { "On" } else { "Off" };
            body = body.push(
                control(
                    self,
                    format!("{name}   ·   {state}"),
                    i == self.selected,
                    Input::Choose(i),
                )
                .width(Fill),
            );
        }
        body.into()
    }
    fn session(&self) -> Element<'_, Message> {
        let note = text("Test session only. Your computer will not change state.")
            .size(15)
            .color(theme::INK_SECONDARY);
        if let Some(action) = self.pending {
            let buttons = row![
                control(self, "Cancel", !self.accept, Input::Cancel),
                control(
                    self,
                    "Confirm simulation",
                    self.accept,
                    Input::Confirm(action)
                )
            ]
            .spacing(10);
            return column![
                text(format!("Simulate {}?", action.label().to_lowercase()))
                    .size(26)
                    .color(theme::INK),
                note,
                buttons
            ]
            .spacing(18)
            .into();
        }
        let mut body =
            column![text("Session controls").size(24).color(theme::INK), note].spacing(10);
        for (i, action) in Action::ALL.into_iter().enumerate() {
            body = body.push(
                control(self, action.label(), i == self.selected, Input::Choose(i)).width(Fill),
            );
        }
        body.into()
    }
}
