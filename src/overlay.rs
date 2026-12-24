use std::time::Instant;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, Subscription, Window, deferred, div,
    prelude::*, px,
};

use crate::model::{
    AppState, DisplayType, NamesState, OverlayDisplay, OverlayMode, ProgressDisplay,
    evaluate_overlay, percentage_progress, search_metric_names,
};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{MONO_FONT, Theme, UI_FONT, UI_FONT_DISPLAY};
use crate::ui::{
    ICON_CHECK, ICON_CLOCK, ICON_LAYERS, ICON_SEARCH, chip, icon, primary_button, progress_bar,
    progress_visual, section_label, status_dot, switch,
};

const MAX_SUGGESTIONS: usize = 8;

pub struct OverlayView {
    state: Entity<AppState>,
    metric: String,
    search_input: Entity<TextInput>,
    total_input: Entity<TextInput>,
    query: String,
    total_text: String,
    suggestions_open: bool,
    suggestion_highlight: usize,
    search_notice: Option<String>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl OverlayView {
    pub fn new(
        state: Entity<AppState>,
        metric: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (field, total_text) = {
            let state = state.read(cx);
            match state.item(&metric) {
                Some(item) => (
                    item.overlay.field.clone(),
                    item.overlay
                        .total_seconds
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                ),
                None => (String::new(), String::new()),
            }
        };

        let search_input = cx.new(|cx| {
            TextInput::new("搜索叠加字段，例如 cpu", Some(ICON_SEARCH), true, cx)
                .with_content(field.clone())
        });
        let total_input = cx.new(|cx| {
            TextInput::new("例如 18000", None, false, cx).with_content(total_text.clone())
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe_in(&state, window, |this, state, window, cx| {
            if state.read(cx).item(&this.metric).is_none() {
                window.remove_window();
            } else {
                cx.notify();
            }
        }));
        subscriptions.push(
            cx.subscribe_in(
                &search_input,
                window,
                |this, _, event, window, cx| match event {
                    TextInputEvent::Changed(text) => {
                        this.query = text.clone();
                        this.search_notice = None;
                        this.suggestions_open = !text.trim().is_empty();
                        this.suggestion_highlight = 0;
                        cx.notify();
                    }
                    TextInputEvent::Submit => {
                        if this.suggestions_open {
                            this.commit_search_selection(window, cx);
                        }
                    }
                    TextInputEvent::MoveUp => {
                        let count = this.suggestion_count(cx);
                        if this.suggestions_open && count > 0 {
                            this.suggestion_highlight =
                                this.suggestion_highlight.saturating_sub(1).min(count - 1);
                            cx.notify();
                        }
                    }
                    TextInputEvent::MoveDown => {
                        let count = this.suggestion_count(cx);
                        if this.suggestions_open && count > 0 {
                            this.suggestion_highlight = (this.suggestion_highlight + 1) % count;
                            cx.notify();
                        }
                    }
                    TextInputEvent::Cancel => {
                        if this.suggestions_open {
                            this.suggestions_open = false;
                            cx.notify();
                        } else {
                            window.remove_window();
                        }
                    }
                },
            ),
        );
        subscriptions.push(
            cx.subscribe_in(
                &total_input,
                window,
                |this, _, event, window, cx| match event {
                    TextInputEvent::Changed(text) => {
                        let digits: String = text
                            .chars()
                            .filter(|ch| ch.is_ascii_digit())
                            .take(12)
                            .collect();
                        if digits != *text {
                            this.total_input.update(cx, |input, cx| {
                                input.set_content(digits.clone(), window, cx);
                            });
                        }
                        this.total_text = digits.clone();
                        this.apply_total(&digits, cx);
                        cx.notify();
                    }
                    TextInputEvent::Cancel => window.remove_window(),
                    _ => {}
                },
            ),
        );

        Self {
            state,
            metric,
            search_input,
            total_input,
            query: field,
            total_text,
            suggestions_open: false,
            suggestion_highlight: 0,
            search_notice: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_initial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
    }

    fn suggestion_count(&self, cx: &App) -> usize {
        let state = self.state.read(cx);
        search_metric_names(&state.names, &self.query)
            .into_iter()
            .take(MAX_SUGGESTIONS)
            .count()
    }

    fn commit_search_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = {
            let state = self.state.read(cx);
            let matches = search_metric_names(&state.names, &self.query);
            if matches.is_empty() {
                None
            } else {
                let index = self.suggestion_highlight.min(matches.len() - 1);
                Some(matches[index].to_string())
            }
        };
        let Some(field) = selected else {
            self.search_notice = Some("没有匹配的指标，请输入关键字并从列表中选择".into());
            cx.notify();
            return;
        };
        self.save_field(&field, window, cx);
    }

    fn save_field(&mut self, field: &str, window: &mut Window, cx: &mut Context<Self>) {
        let metric = self.metric.clone();
        let field_owned = field.to_string();
        let updated = self.state.update(cx, |state, cx| {
            state.update_overlay(&metric, cx, |overlay| {
                overlay.field = field_owned.clone();
            })
        });
        if !updated {
            return;
        }
        self.query = field.to_string();
        self.suggestions_open = false;
        self.suggestion_highlight = 0;
        self.search_notice = None;
        self.search_input.update(cx, |input, cx| {
            input.set_content(field.to_string(), window, cx);
        });
        cx.notify();
    }

    fn apply_total(&mut self, digits: &str, cx: &mut Context<Self>) {
        let parsed = if digits.is_empty() {
            None
        } else {
            digits.parse::<u64>().ok()
        };
        let metric = self.metric.clone();
        let current = {
            let state = self.state.read(cx);
            state
                .item(&metric)
                .and_then(|item| item.overlay.total_seconds)
        };
        if current != parsed {
            self.state.update(cx, |state, cx| {
                state.update_overlay(&metric, cx, |overlay| {
                    overlay.total_seconds = parsed;
                });
            });
        }
    }

    fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        let metric = self.metric.clone();
        let current = {
            let state = self.state.read(cx);
            state
                .item(&metric)
                .map(|item| item.overlay.enabled)
                .unwrap_or(false)
        };
        self.state.update(cx, |state, cx| {
            state.update_overlay(&metric, cx, |overlay| {
                overlay.enabled = !current;
            });
        });
        cx.notify();
    }

    fn select_remaining_mode(&mut self, cx: &mut Context<Self>) {
        let metric = self.metric.clone();
        let current = {
            let state = self.state.read(cx);
            state.item(&metric).and_then(|item| item.overlay.mode)
        };
        if current != Some(OverlayMode::RemainingTime) {
            self.state.update(cx, |state, cx| {
                state.update_overlay(&metric, cx, |overlay| {
                    overlay.mode = Some(OverlayMode::RemainingTime);
                });
            });
        }
        cx.notify();
    }

    pub fn set_metric(&mut self, metric: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, total_text)) = ({
            let state = self.state.read(cx);
            state.item(&metric).map(|item| {
                (
                    item.overlay.field.clone(),
                    item.overlay
                        .total_seconds
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                )
            })
        }) else {
            return;
        };
        self.metric = metric;
        self.query = field.clone();
        self.total_text = total_text.clone();
        self.suggestions_open = false;
        self.suggestion_highlight = 0;
        self.search_notice = None;
        self.search_input.update(cx, |input, cx| {
            input.set_content(field, window, cx);
        });
        self.total_input.update(cx, |input, cx| {
            input.set_content(total_text, window, cx);
        });
        window.set_window_title(&format!("Metric叠加 · {}", self.metric));
        self.search_input
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }
}

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let now = Instant::now();

        let (
            overlay,
            preview,
            preview_progress,
            names_state,
            names_count,
            url_configured,
            suggestions,
            save_error,
        ) = {
            let state = self.state.read(cx);
            let Some(item) = state.item(&self.metric) else {
                return div().size_full().bg(theme.window_bg).into_any_element();
            };
            let overlay = item.overlay.clone();
            let display_type = item.display_type;

            // Preview ignores the enabled flag so users can see the result before switching it on.
            let mut preview_config = overlay.clone();
            preview_config.enabled = true;
            let preview = evaluate_overlay(&preview_config, &state.values, state.updated_at, now);
            let preview_progress = if display_type == DisplayType::Percentage {
                percentage_progress(
                    &item.metric,
                    &preview_config,
                    &state.values,
                    state.updated_at,
                    now,
                )
            } else {
                None
            };

            let suggestions = if self.suggestions_open {
                let matches = search_metric_names(&state.names, &self.query);
                let saved_field = overlay.field.trim();
                matches
                    .into_iter()
                    .take(MAX_SUGGESTIONS)
                    .map(|name| {
                        (
                            name.to_string(),
                            !saved_field.is_empty() && name == saved_field,
                        )
                    })
                    .collect()
            } else {
                Vec::new()
            };

            (
                overlay.clone(),
                preview,
                preview_progress,
                state.names_state.clone(),
                state.names.len(),
                !state.config.prometheus_url.trim().is_empty(),
                suggestions,
                state.save_error.clone(),
            )
        };

        let dropdown: Option<AnyElement> = if self.suggestions_open {
            let content: AnyElement = if suggestions.is_empty() {
                let (text, color) = match &names_state {
                    NamesState::Loading => ("正在加载指标列表…".to_string(), theme.text_muted),
                    NamesState::Error(err) => (format!("指标列表加载失败：{err}"), theme.danger),
                    _ if !url_configured => (
                        "请先在设置页配置并连接 Prometheus 服务器".to_string(),
                        theme.text_muted,
                    ),
                    _ if names_count == 0 => ("指标列表为空".to_string(), theme.text_muted),
                    _ => ("没有匹配的指标".to_string(), theme.text_muted),
                };
                div()
                    .px(px(10.))
                    .py(px(10.))
                    .text_size(px(12.))
                    .text_color(color)
                    .child(text)
                    .into_any_element()
            } else {
                let last_index = suggestions.len().saturating_sub(1);
                let mut column = div().flex().flex_col().gap(px(1.));
                for (index, (name, saved)) in suggestions.iter().enumerate() {
                    let selected = index == self.suggestion_highlight.min(last_index);
                    let name_for_click = name.clone();
                    let mut row = div()
                        .id(("overlay-suggestion", index))
                        .w_full()
                        .h(px(34.))
                        .px(px(10.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .when(selected, |this| this.bg(theme.selected_bg))
                        .hover(|style| style.bg(theme.hover_bg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.save_field(&name_for_click, window, cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(MONO_FONT)
                                .text_size(px(12.5))
                                .text_color(theme.text)
                                .truncate()
                                .child(name.clone()),
                        );
                    if *saved {
                        row = row.child(chip(
                            ("overlay-suggestion-saved", index),
                            "当前字段",
                            theme.accent,
                            theme.selected_bg,
                        ));
                    }
                    column = column.child(row);
                }
                column.into_any_element()
            };

            Some(
                deferred(
                    div()
                        .absolute()
                        .top(px(44.))
                        .left(px(0.))
                        .right(px(0.))
                        .occlude()
                        .rounded(px(8.))
                        .bg(theme.popover_bg)
                        .border_1()
                        .border_color(theme.card_border)
                        .shadow_lg()
                        .py(px(4.))
                        .child(content),
                )
                .with_priority(10)
                .into_any_element(),
            )
        } else {
            None
        };

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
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
                            .child("Metric叠加 · 目标指标"),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .truncate()
                            .child(self.metric.clone()),
                    ),
            );

        let toggle_card = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .p(px(14.))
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
                            .child("启用 Metric叠加"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child("用叠加字段的计算结果替换原始值，并显示在任务栏条上"),
                    ),
            )
            .child(
                switch("overlay-enabled-switch", overlay.enabled, &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_enabled(cx))),
            );

        let saved_field_row: AnyElement = if overlay.field.trim().is_empty() {
            div()
                .h(px(34.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.control_border)
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("尚未选择叠加字段")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .h(px(34.))
                .px(px(10.))
                .rounded(px(6.))
                .bg(theme.row_bg)
                .border_1()
                .border_color(theme.row_border)
                .child(icon(ICON_CHECK, theme.success, 14.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(MONO_FONT)
                        .text_size(px(12.))
                        .text_color(theme.text)
                        .truncate()
                        .child(overlay.field.trim().to_string()),
                )
                .child(chip(
                    "overlay-field-saved",
                    "已保存",
                    theme.text_secondary,
                    theme.hover_bg,
                ))
                .into_any_element()
        };

        let names_hint: Option<AnyElement> = match &names_state {
            NamesState::Loading => Some(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child("指标列表正在加载中…")
                    .into_any_element(),
            ),
            NamesState::Error(err) => Some(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.danger)
                    .truncate()
                    .child(format!("指标列表加载失败，请先回到设置页重新连接：{err}"))
                    .into_any_element(),
            ),
            _ if !url_configured => Some(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child("请先回到设置页配置并连接 Prometheus 服务器")
                    .into_any_element(),
            ),
            _ => None,
        };

        let field_section = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_label(&theme, "叠加字段"))
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(self.search_input.clone())
                    .when_some(dropdown, |this, dropdown| this.child(dropdown)),
            )
            .when_some(
                self.search_notice.as_ref().map(|notice| {
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.danger)
                        .child(notice.clone())
                        .into_any_element()
                }),
                |this, notice| this.child(notice),
            )
            .child(saved_field_row)
            .when_some(names_hint, |this, hint| this.child(hint));

        let mode_selected = overlay.mode == Some(OverlayMode::RemainingTime);
        let mode_option = div()
            .id("mode-remaining-time")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(8.))
            .bg(if mode_selected {
                theme.selected_bg
            } else {
                theme.card_bg
            })
            .border_1()
            .border_color(if mode_selected {
                theme.accent
            } else {
                theme.card_border
            })
            .hover(|style| style.border_color(theme.accent))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.select_remaining_mode(cx)))
            .child(
                div()
                    .size(px(32.))
                    .flex_none()
                    .rounded(px(6.))
                    .bg(theme.selected_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(ICON_CLOCK, theme.accent, 17.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(OverlayMode::RemainingTime.label()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child(OverlayMode::RemainingTime.description()),
                    ),
            )
            .child(
                div()
                    .size(px(18.))
                    .flex_none()
                    .rounded_full()
                    .border_1()
                    .border_color(if mode_selected {
                        theme.accent
                    } else {
                        theme.control_border
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(mode_selected, |this| {
                        this.child(div().size(px(9.)).rounded_full().bg(theme.accent))
                    }),
            );

        let total_valid = if self.total_text.is_empty() {
            None
        } else {
            self.total_text.parse::<u64>().ok().map(|value| value > 0)
        };
        let total_hint: AnyElement = match total_valid {
            Some(false) => div()
                .text_size(px(11.5))
                .text_color(theme.danger)
                .child("请输入大于 0 的整数秒数，例如 5 小时可填写 18000")
                .into_any_element(),
            _ => div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child("例如 5 小时 = 18000 秒。已过时间 =（总时间 − 剩余秒数）÷ 总时间。")
                .into_any_element(),
        };

        let total_section: AnyElement = if mode_selected {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(14.))
                .rounded(px(8.))
                .bg(theme.card_bg)
                .border_1()
                .border_color(theme.card_border)
                .child(section_label(&theme, "总时间（秒）"))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(div().w(px(220.)).child(self.total_input.clone()))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(theme.text_muted)
                                .child("秒"),
                        ),
                )
                .child(total_hint)
                .into_any_element()
        } else {
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child("选择叠加方式后即可配置对应的参数。")
                .into_any_element()
        };

        let mode_section = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_label(&theme, "叠加方式"))
            .child(mode_option)
            .child(total_section);

        let preview_content: AnyElement = match &preview {
            OverlayDisplay::Ready(remaining) => {
                if let Some(progress) = preview_progress {
                    let dual = matches!(progress, ProgressDisplay::Dual { .. });
                    let right_label = if dual { "百分比显示" } else { "已过" };
                    let mut card = div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .font_family(UI_FONT_DISPLAY)
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(format!("剩余 {}", remaining.remaining_text)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.5))
                                        .text_color(theme.text_muted)
                                        .child(if dual {
                                            right_label.to_string()
                                        } else {
                                            format!("{right_label} {:.0}%", remaining.elapsed_pct)
                                        }),
                                ),
                        )
                        .child(progress_visual(
                            progress,
                            &theme,
                            if dual { 8. } else { 4. },
                        ));
                    if dual {
                        card = card.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(14.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(5.))
                                        .child(status_dot(theme.quota_bar, 6.))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(theme.text_muted)
                                                .child("配额已用（100% − 指标百分比）"),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(5.))
                                        .child(status_dot(theme.time_bar, 6.))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(theme.text_muted)
                                                .child("已过时间"),
                                        ),
                                ),
                        );
                    }
                    card.into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .font_family(UI_FONT_DISPLAY)
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(format!("剩余 {}", remaining.remaining_text)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.5))
                                        .text_color(theme.text_muted)
                                        .child(format!("已过 {:.0}%", remaining.elapsed_pct)),
                                ),
                        )
                        .child(progress_bar(remaining.elapsed_pct / 100.0, &theme, 4.))
                        .into_any_element()
                }
            }
            OverlayDisplay::Incomplete { reason } => div()
                .text_size(px(12.))
                .text_color(theme.warning)
                .child(format!("{reason}，完成上方配置后将显示预览。"))
                .into_any_element(),
            OverlayDisplay::Loading => div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("等待拉取叠加字段的数值…")
                .into_any_element(),
            OverlayDisplay::NoData => div()
                .text_size(px(12.))
                .text_color(theme.warning)
                .child("叠加字段当前没有数据。")
                .into_any_element(),
            OverlayDisplay::Error(err) => div()
                .text_size(px(12.))
                .text_color(theme.danger)
                .truncate()
                .child(format!("叠加字段获取失败：{err}"))
                .into_any_element(),
            OverlayDisplay::Disabled => div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("叠加未开启")
                .into_any_element(),
        };

        let preview_card = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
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
                    .gap(px(10.))
                    .child(section_label(&theme, "预览"))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(330.))
                            .truncate()
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .child(overlay.field.trim().to_string()),
                    ),
            )
            .child(preview_content)
            .when(!overlay.enabled, |this| {
                this.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.warning)
                        .child("叠加尚未开启，任务栏条仍会显示原始指标。"),
                )
            });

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
                primary_button("overlay-done-btn", "完成", &theme)
                    .on_click(cx.listener(|_, _, window, _| window.remove_window())),
            );

        div()
            .id("overlay-root")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(22.))
            .bg(theme.window_bg)
            .font_family(UI_FONT)
            .text_color(theme.text)
            .text_size(px(13.5))
            .track_focus(&self.focus_handle)
            .child(header)
            .child(toggle_card)
            .child(field_section)
            .child(mode_section)
            .child(preview_card)
            .child(div().flex_1())
            .child(footer)
            .into_any_element()
    }
}
