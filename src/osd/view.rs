use crate::osd::model::OsdKind;
use crate::theme;
use iced::{
    Alignment, Border, Element, Fill, Padding,
    widget::{container, progress_bar, row, text},
};

pub fn view<'a, M: 'a>(kind: OsdKind) -> Element<'a, M> {
    let (label, value, max, bar_color, pct_text) = match kind {
        OsdKind::Volume { percent, muted } => {
            let tag = if muted { "MUTE" } else { "VOL" };
            let color = if muted {
                theme::ERROR
            } else {
                theme::ACCENT_BG
            };
            let shown = percent.min(100) as f32;
            (tag, shown, 100.0, color, format!("{percent}%"))
        }
        OsdKind::Brightness { percent } => (
            "BRI",
            percent.min(100) as f32,
            100.0,
            theme::ACCENT_BG,
            format!("{percent}%"),
        ),
    };

    let badge = container(text(label).size(12).color(theme::INK))
        .padding([6, 10])
        .style(|_| {
            container::Style::default()
                .background(theme::LAYER3)
                .border(Border::default().rounded(16))
        });

    let bar = progress_bar(0.0..=max, value)
        .length(Fill)
        .girth(8)
        .style(move |_| progress_bar::Style {
            background: theme::LAYER3.into(),
            bar: bar_color.into(),
            border: Border::default().rounded(4),
        });

    let readout = container(text(pct_text).size(13).color(theme::INK))
        .width(46)
        .align_x(iced::alignment::Horizontal::Center);

    container(
        row![badge, bar, readout]
            .spacing(12)
            .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 8.0,
        right: 12.0,
        bottom: 8.0,
        left: 10.0,
    })
    .width(Fill)
    .height(Fill)
    .style(theme::pill_surface)
    .into()
}
