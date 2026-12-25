use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Entity, FontWeight, MouseButton, MouseDownEvent, Rgba, Subscription,
    Window, div, prelude::*, px,
};

use crate::app_controller::{WindowSlots, open_settings_window};
use crate::model::{
    AppState, DisplayType, MetricItem, OverlayDisplay, ProgressDisplay, RawState, evaluate_overlay,
    percentage_progress, raw_state,
};
use crate::theme::{Theme, UI_FONT, UI_FONT_DISPLAY};
use crate::ui::{app_logo, progress_bar, progress_visual, status_dot};

const MAX_COLS: usize = 4;
const ITEM_W: f32 = 228.0;
const ITEM_H: f32 = 48.0;
const ITEM_GAP: f32 = 8.0;
const PAD_X: f32 = 10.0;
const PAD_TOP: f32 = 2.0;
const PAD_BOTTOM: f32 = 8.0;
const LOGO_SIZE: f32 = 30.0;
const PILL_GAP: f32 = 10.0;
const DIVIDER_W: f32 = 1.0;
pub const BAR_MARGIN_X: f32 = 8.0;
pub const BAR_MARGIN_Y: f32 = 6.0;

pub struct BarLayout {
    pub window_width: f32,
    pub window_height: f32,
    pub pill_width: f32,
    pub pill_height: f32,
}

pub fn bar_layout(metric_count: usize) -> BarLayout {
    let count = metric_count.max(1);
    let grid_cols = count.min(MAX_COLS);
    let rows_count = count.div_ceil(MAX_COLS);
    let grid_width = grid_cols as f32 * ITEM_W + grid_cols.saturating_sub(1) as f32 * ITEM_GAP;
    let grid_height = rows_count as f32 * ITEM_H + rows_count.saturating_sub(1) as f32 * ITEM_GAP;
    let pill_width = PAD_X * 2.0 + LOGO_SIZE + DIVIDER_W + grid_width + PILL_GAP * 2.0;
    let pill_height = PAD_TOP + PAD_BOTTOM + grid_height;
    BarLayout {
        window_width: pill_width,
        window_height: pill_height,
        pill_width,
        pill_height,
    }
}

struct ItemVm {
    name: String,
    dot: Rgba,
    value: String,
    value_color: Rgba,
    sub: String,
    progress: Option<f32>,
    main_bar: Option<ProgressDisplay>,
}

pub struct BarView {
    state: Entity<AppState>,
    slots: WindowSlots,
    _subscriptions: Vec<Subscription>,
}

impl BarView {
    pub fn new(
        state: Entity<AppState>,
        slots: WindowSlots,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![cx.observe(&state, |_, _, cx| cx.notify())];
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this.update(cx, |view, cx| {
                    if !view.state.read(cx).config.metrics.is_empty() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            state,
            slots,
            _subscriptions: subscriptions,
        }
    }

    fn open_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let slots = self.slots.clone();
        cx.spawn(async move |_, cx| {
            open_settings_window(cx, state, slots).await;
        })
        .detach();
    }
}

impl Render for BarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let (items, count, opacity) = {
            let state = self.state.read(cx);
            if state.config.metrics.is_empty() {
                return div().size_full().into_any_element();
            }
            let now = Instant::now();
            let items: Vec<ItemVm> = state
                .config
                .metrics
                .iter()
                .map(|item| bar_vm(item, &state, now, &theme))
                .collect();
            (items, state.config.metrics.len(), state.config.bar_opacity)
        };

        let layout = bar_layout(count);
        let pill_width = layout.pill_width;
        let pill_height = layout.pill_height;

        let rows: Vec<Vec<(usize, &ItemVm)>> = items
            .iter()
            .enumerate()
            .collect::<Vec<_>>()
            .chunks(MAX_COLS)
            .map(|chunk| chunk.to_vec())
            .collect();

        let grid = div()
            .flex()
            .flex_col()
            .gap(px(ITEM_GAP))
            .children(rows.into_iter().map(|chunk| {
                div().flex().flex_row().gap(px(ITEM_GAP)).children(
                    chunk
                        .into_iter()
                        .map(|(index, vm)| render_item(index, vm, &theme)),
                )
            }));

        let divider_height = (pill_height - PAD_TOP - PAD_BOTTOM) * 0.55;
        let pill = div()
            .id("bar-pill")
            .w(px(pill_width))
            .h(px(pill_height))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(PILL_GAP))
            .px(px(PAD_X))
            .pt(px(PAD_TOP))
            .pb(px(PAD_BOTTOM))
            .rounded(px(12.))
            .bg(theme.bar_bg)
            .border_1()
            .border_color(theme.bar_border)
            .opacity(opacity)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if event.click_count == 2 {
                        this.open_settings(window, cx);
                    }
                }),
            )
            .child(app_logo(LOGO_SIZE))
            .child(
                div()
                    .w(px(DIVIDER_W))
                    .h(px(divider_height))
                    .flex_none()
                    .bg(theme.divider),
            )
            .child(grid);

        div()
            .id("bar-root")
            .size_full()
            .flex()
            .child(pill)
            .into_any_element()
    }
}

fn render_item(index: usize, vm: &ItemVm, theme: &Theme) -> AnyElement {
    let mut item = div()
        .id(("bar-item", index))
        .w(px(ITEM_W))
        .h(px(ITEM_H))
        .flex_none()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(2.))
        .px(px(4.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .w_full()
                .child(status_dot(vm.dot, 6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .top(px(-2.))
                        .font_family(UI_FONT)
                        .text_size(px(11.))
                        .text_color(theme.text_secondary)
                        .truncate()
                        .child(vm.name.clone()),
                ),
        );

    if let Some(progress) = vm.main_bar {
        // `.w_full()` inside the padded item stretches to the item edge, which
        // puts the bar nearly flush with the pill border. Reserve a right inset
        // so percentage bars end with the same visual margin as the card.
        item = item.child(
            div()
                .w_full()
                .pt(px(5.))
                .top(px(-2.))
                .flex()
                .flex_row()
                .child(
                    div()
                        .w(px(ITEM_W - 16.0))
                        .child(progress_visual(progress, theme, 8.)),
                ),
        );
    } else {
        let footer_progress = match vm.progress {
            Some(fraction) => progress_bar(fraction, theme, 3.),
            None => div().h(px(3.)).w_full(),
        };
        item = item
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .w_full()
                    .child(
                        div()
                            .min_w_0()
                            .font_family(UI_FONT_DISPLAY)
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(vm.value_color)
                            .truncate()
                            .child(vm.value.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(UI_FONT)
                            .text_size(px(10.5))
                            .text_color(theme.text_muted)
                            .child(vm.sub.clone()),
                    ),
            )
            .child(footer_progress);
    }
    item.into_any_element()
}

fn bar_vm(item: &MetricItem, state: &AppState, now: Instant, theme: &Theme) -> ItemVm {
    if item.display_type == DisplayType::Percentage {
        return percentage_bar_vm(item, state, now, theme);
    }
    value_bar_vm(item, state, now, theme)
}

fn percentage_bar_vm(item: &MetricItem, state: &AppState, now: Instant, theme: &Theme) -> ItemVm {
    let name = item.metric.clone();
    if let Some(progress) = percentage_progress(
        &item.metric,
        &item.overlay,
        &state.values,
        state.updated_at,
        now,
    ) {
        return ItemVm {
            name,
            dot: theme.success,
            value: String::new(),
            value_color: theme.text,
            sub: String::new(),
            progress: None,
            main_bar: Some(progress),
        };
    }

    // Percentage display has no usable value yet (or its overlay is incomplete):
    // fall back to the same status text used by the numeric view.
    let overlay_display = evaluate_overlay(&item.overlay, &state.values, state.updated_at, now);
    let raw = raw_state(state, &item.metric);
    let unusable_percent = matches!(overlay_display, OverlayDisplay::Ready(_))
        || (matches!(overlay_display, OverlayDisplay::Disabled)
            && matches!(raw, RawState::Value { .. }));
    if unusable_percent {
        raw_status_bar_vm(&name, raw, theme)
    } else {
        value_bar_vm(item, state, now, theme)
    }
}

fn raw_status_bar_vm(name: &str, raw: RawState<'_>, theme: &Theme) -> ItemVm {
    let (dot, value, value_color, sub) = match raw {
        RawState::Unconfigured => (theme.text_muted, "—", theme.text_secondary, "未连接"),
        RawState::Loading => (theme.accent, "—", theme.text_secondary, "加载中"),
        RawState::NoData => (theme.warning, "—", theme.text_secondary, "无数据"),
        RawState::Error(_) => (theme.danger, "—", theme.danger, "获取失败"),
        RawState::Value { .. } => (theme.warning, "—", theme.text_secondary, "无效百分比"),
    };
    ItemVm {
        name: name.to_string(),
        dot,
        value: value.to_string(),
        value_color,
        sub: sub.to_string(),
        progress: None,
        main_bar: None,
    }
}

fn value_bar_vm(item: &MetricItem, state: &AppState, now: Instant, theme: &Theme) -> ItemVm {
    let name = item.metric.clone();
    match evaluate_overlay(&item.overlay, &state.values, state.updated_at, now) {
        OverlayDisplay::Disabled => match raw_state(state, &item.metric) {
            RawState::Unconfigured => ItemVm {
                name,
                dot: theme.text_muted,
                value: "—".into(),
                value_color: theme.text_secondary,
                sub: "未连接".into(),
                progress: None,
                main_bar: None,
            },
            RawState::Loading => ItemVm {
                name,
                dot: theme.accent,
                value: "—".into(),
                value_color: theme.text_secondary,
                sub: "加载中".into(),
                progress: None,
                main_bar: None,
            },
            RawState::Value {
                formatted,
                series_count,
            } => ItemVm {
                name,
                dot: theme.success,
                value: formatted,
                value_color: theme.text,
                sub: if series_count > 1 {
                    format!("{series_count} 序列")
                } else {
                    "原始值".into()
                },
                progress: None,
                main_bar: None,
            },
            RawState::NoData => ItemVm {
                name,
                dot: theme.warning,
                value: "—".into(),
                value_color: theme.text_secondary,
                sub: "无数据".into(),
                progress: None,
                main_bar: None,
            },
            RawState::Error(_) => ItemVm {
                name,
                dot: theme.danger,
                value: "—".into(),
                value_color: theme.danger,
                sub: "获取失败".into(),
                progress: None,
                main_bar: None,
            },
        },
        OverlayDisplay::Incomplete { reason } => ItemVm {
            name,
            dot: theme.warning,
            value: "—".into(),
            value_color: theme.text_secondary,
            sub: reason.into(),
            progress: Some(0.0),
            main_bar: None,
        },
        OverlayDisplay::Loading => ItemVm {
            name,
            dot: theme.accent,
            value: "—".into(),
            value_color: theme.text_secondary,
            sub: "加载中".into(),
            progress: Some(0.0),
            main_bar: None,
        },
        OverlayDisplay::NoData => ItemVm {
            name,
            dot: theme.warning,
            value: "—".into(),
            value_color: theme.text_secondary,
            sub: "无数据".into(),
            progress: Some(0.0),
            main_bar: None,
        },
        OverlayDisplay::Error(_) => ItemVm {
            name,
            dot: theme.danger,
            value: "—".into(),
            value_color: theme.danger,
            sub: "获取失败".into(),
            progress: Some(0.0),
            main_bar: None,
        },
        OverlayDisplay::Ready(remaining) => ItemVm {
            name,
            dot: theme.success,
            value: format!("剩余 {}", remaining.remaining_text),
            value_color: theme.text,
            sub: format!("已过 {:.0}%", remaining.elapsed_pct),
            progress: Some(remaining.elapsed_pct / 100.0),
            main_bar: None,
        },
    }
}
