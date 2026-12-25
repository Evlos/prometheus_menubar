use gpui::{
    AnyElement, ClickEvent, Context, Entity, FocusHandle, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Subscription, Window, div, prelude::*, px, relative,
};

use crate::app_controller::BAR_SETTINGS_SIZE;
use crate::model::{AppState, BAR_OPACITY_MAX, BAR_OPACITY_MIN, BarPosition};
use crate::theme::{Theme, UI_FONT, UI_FONT_DISPLAY};
use crate::ui::{ICON_LAYERS, chip, icon, primary_button, section_label, switch};

const ROOT_PADDING: f32 = 22.0;
const CARD_PADDING: f32 = 18.0;
const TRACK_LEFT: f32 = ROOT_PADDING + CARD_PADDING;
const TRACK_WIDTH: f32 = BAR_SETTINGS_SIZE.0 - 2.0 * TRACK_LEFT;
const SLIDER_HEIGHT: f32 = 28.0;
const KNOB_SIZE: f32 = 16.0;

pub struct BarSettingsView {
    state: Entity<AppState>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl BarSettingsView {
    pub fn new(
        state: Entity<AppState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![subscription],
        }
    }

    pub fn focus_initial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
    }

    fn toggle_show_bar(&mut self, cx: &mut Context<Self>) {
        let current = self.state.read(cx).config.show_bar;
        self.state
            .update(cx, |state, cx| state.set_show_bar(!current, cx));
    }

    fn select_position(&mut self, position: BarPosition, cx: &mut Context<Self>) {
        self.state
            .update(cx, |state, cx| state.set_bar_position(position, cx));
    }

    fn set_opacity_from_x(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let offset = f32::from(x - px(TRACK_LEFT));
        let fraction = (offset / TRACK_WIDTH).clamp(0.0, 1.0);
        let opacity = BAR_OPACITY_MIN + fraction * (BAR_OPACITY_MAX - BAR_OPACITY_MIN);
        self.state
            .update(cx, |state, cx| state.set_bar_opacity(opacity, cx));
    }

    fn on_slider_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == MouseButton::Left {
            self.set_opacity_from_x(event.position.x, cx);
        }
    }

    fn on_slider_click(
        &mut self,
        event: &ClickEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_opacity_from_x(event.position().x, cx);
    }

    fn on_slider_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.dragging() {
            self.set_opacity_from_x(event.position.x, cx);
        }
    }
}

fn corner_preview(position: BarPosition, selected: bool, theme: &Theme) -> gpui::Div {
    let preview_w = 66.0;
    let preview_h = 34.0;
    let pill_w = 26.0;
    let pill_h = 6.0;
    let inset = 5.0;
    let left = if position.is_left() {
        inset
    } else {
        preview_w - pill_w - inset
    };
    let top = if position.is_top() {
        inset
    } else {
        preview_h - pill_h - inset
    };

    div()
        .relative()
        .w(px(preview_w))
        .h(px(preview_h))
        .flex_none()
        .rounded(px(6.))
        .bg(if selected {
            theme.window_bg
        } else {
            theme.row_bg
        })
        .border_1()
        .border_color(if selected {
            theme.accent
        } else {
            theme.row_border
        })
        .child(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(pill_w))
                .h(px(pill_h))
                .rounded_full()
                .bg(if selected {
                    theme.accent
                } else {
                    theme.text_muted
                }),
        )
}

fn position_option(
    index: usize,
    position: BarPosition,
    selected: bool,
    theme: &Theme,
    cx: &mut Context<BarSettingsView>,
) -> AnyElement {
    div()
        .id(("bar-position", index))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .p(px(10.))
        .rounded(px(8.))
        .bg(if selected {
            theme.selected_bg
        } else {
            theme.row_bg
        })
        .border_1()
        .border_color(if selected {
            theme.accent
        } else {
            theme.row_border
        })
        .hover(|style| style.border_color(theme.accent))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| this.select_position(position, cx)))
        .child(corner_preview(position, selected, theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if selected {
                    theme.accent
                } else {
                    theme.text
                })
                .child(position.label()),
        )
        .child(
            div()
                .size(px(18.))
                .flex_none()
                .rounded_full()
                .border_1()
                .border_color(if selected {
                    theme.accent
                } else {
                    theme.control_border
                })
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |this| {
                    this.child(div().size(px(9.)).rounded_full().bg(theme.accent))
                }),
        )
        .into_any_element()
}

impl Render for BarSettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let (show_bar, position, opacity, metric_count, save_error) = {
            let state = self.state.read(cx);
            (
                state.config.show_bar,
                state.config.bar_position,
                state.config.bar_opacity,
                state.config.metrics.len(),
                state.save_error.clone(),
            )
        };

        let opacity_fraction = ((opacity - BAR_OPACITY_MIN) / (BAR_OPACITY_MAX - BAR_OPACITY_MIN))
            .clamp(0.0, 1.0);
        let opacity_percent = (opacity * 100.0).round() as i32;
        let knob_left = opacity_fraction * (TRACK_WIDTH - KNOB_SIZE);

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .min_w_0()
                    .child(
                        div()
                            .size(px(34.))
                            .flex_none()
                            .rounded(px(8.))
                            .bg(theme.selected_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(ICON_LAYERS, theme.accent, 18.)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child("Prometheus Menubar"),
                            )
                            .child(
                                div()
                                    .font_family(UI_FONT_DISPLAY)
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child("悬浮窗设置"),
                            ),
                    ),
            )
            .child(chip(
                "bar-status-chip",
                if show_bar { "已开启" } else { "已关闭" },
                if show_bar {
                    theme.accent
                } else {
                    theme.text_muted
                },
                if show_bar {
                    theme.selected_bg
                } else {
                    theme.hover_bg
                },
            ));

        let toggle_hint = if metric_count == 0 {
            "尚未添加指标；添加指标后悬浮条才会出现".to_string()
        } else {
            format!("启用后，{metric_count} 个已添加指标会显示在悬浮条中")
        };
        let toggle_card = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .p(px(16.))
            .rounded(px(8.))
            .bg(theme.card_bg)
            .border_1()
            .border_color(theme.card_border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child("显示悬浮窗"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(if metric_count == 0 {
                                theme.warning
                            } else {
                                theme.text_muted
                            })
                            .child(toggle_hint),
                    ),
            )
            .child(
                switch("show-bar-switch", show_bar, &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_show_bar(cx))),
            );

        let position_grid = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(BarPosition::ALL.chunks(2).enumerate().map(|(row_index, row)| {
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .children(row.iter().enumerate().map(|(col_index, &corner)| {
                        position_option(
                            row_index * 2 + col_index,
                            corner,
                            corner == position,
                            &theme,
                            cx,
                        )
                    }))
            }));

        let position_card = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(CARD_PADDING))
            .rounded(px(8.))
            .bg(theme.card_bg)
            .border_1()
            .border_color(theme.card_border)
            .child(section_label(&theme, "停靠位置"))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child("选择悬浮条在屏幕工作区中的停靠角落"),
            )
            .child(position_grid);

        let opacity_card = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(CARD_PADDING))
            .rounded(px(8.))
            .bg(theme.card_bg)
            .border_1()
            .border_color(theme.card_border)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(section_label(&theme, "透明度"))
                    .child(
                        div()
                            .flex_none()
                            .font_family(UI_FONT_DISPLAY)
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(format!("{opacity_percent}%")),
                    ),
            )
            .child(
                div()
                    .id("bar-opacity-slider")
                    .relative()
                    .w(px(TRACK_WIDTH))
                    .h(px(SLIDER_HEIGHT))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(Self::on_slider_mouse_down),
                    )
                    .on_mouse_move(cx.listener(Self::on_slider_mouse_move))
                    .on_click(cx.listener(Self::on_slider_click))
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .bg(theme.bar_track)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(opacity_fraction))
                                    .rounded_full()
                                    .bg(theme.accent),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px((SLIDER_HEIGHT - KNOB_SIZE) / 2.0))
                            .left(px(knob_left))
                            .size(px(KNOB_SIZE))
                            .rounded_full()
                            .bg(theme.knob)
                            .border_1()
                            .border_color(theme.accent),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .w(px(TRACK_WIDTH))
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(format!("{:.0}%", BAR_OPACITY_MIN * 100.0))
                    .child(format!("{:.0}%", BAR_OPACITY_MAX * 100.0)),
            );

        let footer_left: AnyElement = match save_error {
            Some(err) => div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(theme.danger)
                .truncate()
                .child(err)
                .into_any_element(),
            None => div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child("所有更改自动保存")
                .into_any_element(),
        };

        let footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .child(footer_left)
            .child(
                primary_button("bar-settings-done-btn", "完成", &theme)
                    .on_click(cx.listener(|_, _, window, _| window.remove_window())),
            );

        div()
            .id("bar-settings-root")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(ROOT_PADDING))
            .bg(theme.window_bg)
            .font_family(UI_FONT)
            .text_color(theme.text)
            .text_size(px(13.5))
            .track_focus(&self.focus_handle)
            .child(header)
            .child(toggle_card)
            .child(position_card)
            .child(opacity_card)
            .child(div().flex_1())
            .child(footer)
    }
}
