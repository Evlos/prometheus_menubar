use gpui::{
    Div, ElementId, FontWeight, Rgba, SharedString, Stateful, Svg, div, prelude::*, px, relative,
    rgb, svg,
};

use crate::model::ProgressDisplay;
use crate::theme::Theme;

pub const ICON_SEARCH: &[u8] = include_bytes!("../assets/icons/search.svg");
pub const ICON_X: &[u8] = include_bytes!("../assets/icons/x.svg");
pub const ICON_CHECK: &[u8] = include_bytes!("../assets/icons/check.svg");
pub const ICON_REFRESH: &[u8] = include_bytes!("../assets/icons/refresh.svg");
pub const ICON_TRASH: &[u8] = include_bytes!("../assets/icons/trash.svg");
pub const ICON_LAYERS: &[u8] = include_bytes!("../assets/icons/layers.svg");
pub const ICON_CLOCK: &[u8] = include_bytes!("../assets/icons/clock.svg");
pub const ICON_CHART: &[u8] = include_bytes!("../assets/icons/chart.svg");
pub const ICON_GLOBE: &[u8] = include_bytes!("../assets/icons/globe.svg");

pub fn icon(data: &'static [u8], color: Rgba, size: f32) -> Svg {
    svg()
        .data(data)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

/// Brand mark: orange rounded tile with three white metric bars.
pub fn app_logo(size: f32) -> Div {
    let bar = |width: f32, height: f32| {
        div()
            .w(px(width))
            .h(px(height))
            .rounded(px(width / 2.0))
            .bg(rgb(0xFFFFFF))
    };
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(size * 0.25))
        .bg(rgb(0xE6522C))
        .flex()
        .flex_row()
        .items_end()
        .justify_center()
        .gap(px(size * 0.09))
        .pb(px(size * 0.22))
        .child(bar(size * 0.14, size * 0.32))
        .child(bar(size * 0.14, size * 0.50))
        .child(bar(size * 0.14, size * 0.24))
}

pub fn section_label(theme: &Theme, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_secondary)
        .child(text)
}

pub fn card(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.card_border)
        .rounded(px(8.))
        .p(px(18.))
        .gap(px(12.))
}

pub fn primary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(38.))
        .px(px(16.))
        .rounded(px(6.))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .bg(theme.accent)
        .hover(|style| style.bg(theme.accent_hover))
        .active(|style| style.opacity(0.88))
        .text_color(theme.accent_text)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .child(label)
}

pub fn subtle_icon_button(
    id: impl Into<ElementId>,
    icon_data: &'static [u8],
    color: Rgba,
    hover_bg: Rgba,
    size: f32,
    icon_size: f32,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .hover(move |style| style.bg(hover_bg))
        .cursor_pointer()
        .child(icon(icon_data, color, icon_size))
}

pub fn status_dot(color: Rgba, size: f32) -> Div {
    div().size(px(size)).rounded_full().bg(color).flex_none()
}

pub fn switch(id: impl Into<ElementId>, on: bool, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(40.))
        .h(px(22.))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .rounded_full()
        .bg(if on { theme.accent } else { theme.switch_off })
        .px(px(3.))
        .when(on, |this| this.justify_end())
        .when(!on, |this| this.justify_start())
        .cursor_pointer()
        .child(div().size(px(16.)).rounded_full().bg(theme.knob))
}

pub fn progress_bar(fraction: f32, theme: &Theme, height: f32) -> Div {
    let fraction = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(theme.bar_track)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(fraction))
                .rounded_full()
                .bg(theme.accent),
        )
}

/// Renders a single bar, or two bars sharing one track. The second bar is
/// the reference design's quota-used / elapsed-time comparison: the quota segment
/// starts at the left, and the elapsed-time segment continues behind it.
pub fn progress_visual(progress: ProgressDisplay, theme: &Theme, height: f32) -> Div {
    match progress {
        ProgressDisplay::Single { fraction } => progress_bar(fraction, theme, height),
        ProgressDisplay::Dual { used, elapsed } => {
            let used = used.clamp(0.0, 1.0);
            let elapsed = elapsed.clamp(0.0, 1.0);
            let time_tail = (elapsed - used).max(0.0);
            div()
                .w_full()
                .h(px(height))
                .rounded_full()
                .bg(theme.bar_track)
                .overflow_hidden()
                .flex()
                .flex_row()
                .child(
                    div()
                        .h_full()
                        .flex_none()
                        .w(relative(used))
                        .bg(theme.quota_bar),
                )
                .when(time_tail > 0.0, |this| {
                    this.child(
                        div()
                            .h_full()
                            .flex_none()
                            .w(relative(time_tail))
                            .bg(theme.time_bar),
                    )
                })
                .child(div().h_full().flex_1())
        }
    }
}

pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    fg: Rgba,
    bg: Rgba,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(20.))
        .px(px(8.))
        .rounded_full()
        .flex_none()
        .flex()
        .items_center()
        .bg(bg)
        .text_color(fg)
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}
