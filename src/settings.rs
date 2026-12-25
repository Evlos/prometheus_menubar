use std::time::Instant;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, Rgba, Subscription, Window,
    deferred, div, prelude::*, px,
};

use crate::app_controller::{WindowSlots, open_bar_settings_window, open_overlay_window};
use crate::model::{
    AppState, DisplayType, MetricItem, NamesState, OverlayDisplay, ProgressDisplay, RawState,
    evaluate_overlay, format_age, percentage_progress, raw_state, search_metric_names,
};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{MONO_FONT, Theme, UI_FONT, UI_FONT_DISPLAY};
use crate::ui::{
    ICON_CHART, ICON_GLOBE, ICON_LAYERS, ICON_REFRESH, ICON_SEARCH, ICON_TRASH, app_logo, card,
    chip, icon, primary_button, progress_visual, section_label, status_dot, subtle_icon_button,
};

const MAX_SUGGESTIONS: usize = 8;

#[derive(Clone, Copy)]
enum NoticeTone {
    Info,
    Success,
}

#[derive(Clone)]
struct Notice {
    text: String,
    tone: NoticeTone,
}

struct RowVm {
    metric: String,
    display_type: DisplayType,
    detail: String,
    detail_is_error: bool,
    value: String,
    value_sub: String,
    value_color: Rgba,
    sub_color: Rgba,
    progress: Option<ProgressDisplay>,
    overlay_enabled: bool,
    dot: Rgba,
}

pub struct SettingsView {
    state: Entity<AppState>,
    slots: WindowSlots,
    url_input: Entity<TextInput>,
    search_input: Entity<TextInput>,
    url_query: String,
    search_query: String,
    suggestions_open: bool,
    suggestion_highlight: usize,
    url_error: Option<String>,
    notice: Option<Notice>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(
        state: Entity<AppState>,
        slots: WindowSlots,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_url = state.read(cx).config.prometheus_url.clone();
        let url_input = cx.new(|cx| {
            TextInput::new("https://prometheus.example.com/", Some(ICON_GLOBE), false, cx)
                .with_content(initial_url.clone())
        });
        let search_input =
            cx.new(|cx| TextInput::new("搜索指标，例如 cpu", Some(ICON_SEARCH), true, cx));

        let mut subscriptions = vec![cx.observe(&state, |_, _, cx| cx.notify())];
        subscriptions.push(
            cx.subscribe_in(
                &url_input,
                window,
                |this, _, event, window, cx| match event {
                    TextInputEvent::Changed(text) => {
                        this.url_query = text.clone();
                        this.url_error = None;
                        cx.notify();
                    }
                    TextInputEvent::Submit => this.connect(window, cx),
                    TextInputEvent::Cancel => {
                        if this.url_error.take().is_some() {
                            cx.notify();
                        }
                    }
                    _ => {}
                },
            ),
        );
        subscriptions.push(
            cx.subscribe_in(
                &search_input,
                window,
                |this, _, event, window, cx| match event {
                    TextInputEvent::Changed(text) => {
                        this.search_query = text.clone();
                        this.notice = None;
                        this.suggestions_open = !text.trim().is_empty();
                        this.suggestion_highlight = 0;
                        cx.notify();
                    }
                    TextInputEvent::Submit => this.commit_search_selection(window, cx),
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
                        }
                    }
                },
            ),
        );

        Self {
            state,
            slots,
            url_input,
            search_input,
            url_query: initial_url,
            search_query: String::new(),
            suggestions_open: false,
            suggestion_highlight: 0,
            url_error: None,
            notice: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_initial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.url_query.trim().is_empty() {
            self.url_input
                .update(cx, |input, cx| input.focus(window, cx));
        } else {
            self.search_input
                .update(cx, |input, cx| input.focus(window, cx));
        }
    }

    pub fn on_activated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_initial(window, cx);
        cx.notify();
    }

    fn suggestion_count(&self, cx: &App) -> usize {
        let state = self.state.read(cx);
        search_metric_names(&state.names, &self.search_query)
            .into_iter()
            .take(MAX_SUGGESTIONS)
            .count()
    }

    fn commit_search_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = {
            let state = self.state.read(cx);
            let matches = search_metric_names(&state.names, &self.search_query);
            if matches.is_empty() {
                None
            } else {
                let index = self.suggestion_highlight.min(matches.len() - 1);
                Some(matches[index].to_string())
            }
        };
        let Some(name) = selected else {
            return;
        };
        self.add_named_metric(&name, window, cx);
    }

    fn add_named_metric(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.read(cx).has_metric(name) {
            self.notice = Some(Notice {
                text: format!("{name} 已在列表中"),
                tone: NoticeTone::Info,
            });
            self.suggestions_open = false;
            cx.notify();
            return;
        }
        let added = self
            .state
            .update(cx, |state, cx| state.add_metric(name, cx));
        if added {
            self.notice = Some(Notice {
                text: format!("已添加 {name}"),
                tone: NoticeTone::Success,
            });
            self.search_query.clear();
            self.suggestions_open = false;
            self.suggestion_highlight = 0;
            self.search_input
                .update(cx, |input, cx| input.set_content("", window, cx));
            cx.notify();
        }
    }

    fn remove_metric(&mut self, metric: &str, cx: &mut Context<Self>) {
        let removed = self
            .state
            .update(cx, |state, cx| state.remove_metric(metric, cx));
        if removed {
            self.notice = Some(Notice {
                text: format!("已移除 {metric}"),
                tone: NoticeTone::Info,
            });
        }
        cx.notify();
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.url_query.clone();
        let result = self
            .state
            .update(cx, |state, cx| state.connect_url(&raw, cx));
        match result {
            Ok(()) => {
                self.url_error = None;
                let normalized = self.state.read(cx).config.prometheus_url.clone();
                self.url_query = normalized.clone();
                self.url_input
                    .update(cx, |input, cx| input.set_content(normalized, window, cx));
                self.search_input
                    .update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
            }
            Err(err) => {
                self.url_error = Some(err);
                cx.notify();
            }
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.refresh_now(cx));
    }

    fn open_bar_settings(&mut self, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let slots = self.slots.clone();
        cx.spawn(async move |_, cx| {
            open_bar_settings_window(cx, state, slots).await;
        })
        .detach();
    }

    fn toggle_display(&mut self, metric: &str, cx: &mut Context<Self>) {
        let current = self
            .state
            .read(cx)
            .item(metric)
            .map(|item| item.display_type)
            .unwrap_or_default();
        self.state.update(cx, |state, cx| {
            state.set_display_type(metric, current.toggle(), cx);
        });
    }

    fn open_overlay(&mut self, metric: String, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let slots = self.slots.clone();
        let anchor = window.bounds();
        cx.spawn(async move |_, cx| {
            open_overlay_window(cx, state, slots, metric, Some(anchor)).await;
        })
        .detach();
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let now = Instant::now();

        let (
            rows,
            status_dot_color,
            status_text_color,
            status_text,
            refreshing,
            save_error,
            config_path,
            url_configured,
            names_state,
            names_count,
            suggestions,
            total_matches,
        ) = {
            let state = self.state.read(cx);
            let rows: Vec<RowVm> = state
                .config
                .metrics
                .iter()
                .map(|item| row_vm(item, &state, now, &theme))
                .collect();

            let (status_dot_color, status_text_color, status_text) =
                if let Some(err) = &self.url_error {
                    (theme.danger, theme.danger, err.clone())
                } else if state.config.prometheus_url.trim().is_empty() {
                    (
                        theme.text_muted,
                        theme.text_muted,
                        "尚未配置 Prometheus 服务器".to_string(),
                    )
                } else {
                    match &state.names_state {
                        NamesState::Idle => {
                            (theme.text_muted, theme.text_muted, "尚未连接".to_string())
                        }
                        NamesState::Loading => (
                            theme.accent,
                            theme.text_secondary,
                            "正在连接并获取指标列表…".to_string(),
                        ),
                        NamesState::Ready => {
                            let base = format!("已连接 · {} 个指标", state.names.len());
                            let text = match state.updated_at {
                                Some(updated_at) => {
                                    format!("{base} · {}", format_age(Some(updated_at), now))
                                }
                                None => base,
                            };
                            (theme.success, theme.text_secondary, text)
                        }
                        NamesState::Error(err) => {
                            (theme.danger, theme.danger, format!("连接失败：{err}"))
                        }
                    }
                };

            let (suggestions, total_matches) = if self.suggestions_open {
                let matches = search_metric_names(&state.names, &self.search_query);
                let total = matches.len();
                let items = matches
                    .into_iter()
                    .take(MAX_SUGGESTIONS)
                    .map(|name| (name.to_string(), state.has_metric(name)))
                    .collect();
                (items, total)
            } else {
                (Vec::new(), 0)
            };

            (
                rows,
                status_dot_color,
                status_text_color,
                status_text,
                state.refreshing,
                state.save_error.clone(),
                state.config_path.clone(),
                !state.config.prometheus_url.trim().is_empty(),
                state.names_state.clone(),
                state.names.len(),
                suggestions,
                total_matches,
            )
        };

        let dropdown: Option<AnyElement> = if self.suggestions_open {
            let content: AnyElement = if suggestions.is_empty() {
                let (text, color) = match &names_state {
                    NamesState::Loading => ("正在加载指标列表…".to_string(), theme.text_muted),
                    NamesState::Error(err) => (format!("指标列表加载失败：{err}"), theme.danger),
                    _ if !url_configured => (
                        "请先保存并连接 Prometheus 服务器".to_string(),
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
                for (index, (name, already_added)) in suggestions.iter().enumerate() {
                    let selected = index == self.suggestion_highlight.min(last_index);
                    let name_for_click = name.clone();
                    let mut row = div()
                        .id(("suggestion", index))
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
                            this.add_named_metric(&name_for_click, window, cx);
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
                    if *already_added {
                        row = row.child(chip(
                            ("suggestion-added", index),
                            "已添加",
                            theme.accent,
                            theme.selected_bg,
                        ));
                    }
                    column = column.child(row);
                }
                if total_matches > suggestions.len() {
                    column = column.child(
                        div()
                            .px(px(10.))
                            .py(px(6.))
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .child(format!(
                                "还有 {} 项匹配，继续输入以缩小范围",
                                total_matches - suggestions.len()
                            )),
                    );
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

        let notice_row: Option<AnyElement> = self.notice.as_ref().map(|notice| {
            let color = match notice.tone {
                NoticeTone::Info => theme.text_secondary,
                NoticeTone::Success => theme.success,
            };
            div()
                .text_size(px(11.5))
                .text_color(color)
                .child(notice.text.clone())
                .into_any_element()
        });

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .min_w_0()
                    .child(app_logo(36.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .min_w_0()
                            .child(
                                div()
                                    .font_family(UI_FONT_DISPLAY)
                                    .text_size(px(19.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child("Prometheus Menubar"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.text_muted)
                                    .truncate()
                                    .child("设置指标并在任务栏上方实时查看 Prometheus 数据"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .flex_none()
                    .child(
                        div()
                            .id("bar-settings-btn")
                            .h(px(34.))
                            .px(px(12.))
                            .flex_none()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .rounded(px(6.))
                            .bg(theme.control_bg)
                            .border_1()
                            .border_color(theme.control_border)
                            .hover(|style| style.bg(theme.control_hover))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.open_bar_settings(cx)))
                            .child(icon(ICON_LAYERS, theme.text_secondary, 14.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child("悬浮窗设置"),
                            ),
                    )
                    .child(
                        div()
                            .id("refresh-btn")
                            .h(px(34.))
                            .px(px(12.))
                            .flex_none()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .rounded(px(6.))
                            .bg(theme.control_bg)
                            .border_1()
                            .border_color(theme.control_border)
                            .hover(|style| style.bg(theme.control_hover))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                            .child(icon(ICON_REFRESH, theme.text_secondary, 14.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child(if refreshing { "刷新中…" } else { "刷新" }),
                            ),
                    ),
            );

        let url_card = card(&theme)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(section_label(&theme, "Prometheus 服务器"))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child("数据每 10 秒自动刷新"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(self.url_input.clone()))
                    .child(
                        primary_button("connect-btn", "保存并连接", &theme)
                            .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(status_dot(status_dot_color, 8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(status_text_color)
                            .truncate()
                            .child(status_text),
                    ),
            );

        let search_card = card(&theme)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(section_label(&theme, "添加指标"))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child("输入关键字，↑↓ 选择，回车添加"),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(self.search_input.clone())
                    .when_some(dropdown, |this, dropdown| this.child(dropdown)),
            )
            .when_some(notice_row, |this, notice| this.child(notice));

        let row_elements: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(index, row)| render_metric_row(index, row, &theme, cx))
            .collect();

        let list_header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(section_label(&theme, "已添加的指标"))
            .child(chip(
                "metric-count",
                row_elements.len().to_string(),
                theme.text_secondary,
                theme.hover_bg,
            ));

        let list_content: AnyElement = if row_elements.is_empty() {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(
                    div()
                        .size(px(48.))
                        .rounded_full()
                        .bg(theme.selected_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(ICON_CHART, theme.accent, 22.)),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child("还没有添加指标"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child("在上方输入关键字搜索指标，按回车即可添加到任务栏。"),
                )
                .into_any_element()
        } else {
            div()
                .id("metrics-scroll")
                .flex()
                .flex_col()
                .gap(px(8.))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(row_elements)
                .into_any_element()
        };

        let list_card = card(&theme)
            .flex_1()
            .min_h_0()
            .child(list_header)
            .child(list_content);

        let footer_left: AnyElement = match save_error {
            Some(err) => div()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(theme.danger)
                .truncate()
                .child(err)
                .into_any_element(),
            None => div()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .truncate()
                .child(format!("配置自动保存 · {}", config_path.display()))
                .into_any_element(),
        };

        let footer = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .pt(px(2.))
            .child(footer_left)
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child("双击托盘图标可打开此窗口"),
            );

        div()
            .id("settings-root")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(24.))
            .bg(theme.window_bg)
            .font_family(UI_FONT)
            .text_color(theme.text)
            .text_size(px(13.5))
            .track_focus(&self.focus_handle)
            .child(header)
            .child(url_card)
            .child(search_card)
            .child(list_card)
            .child(footer)
    }
}

fn render_metric_row(
    index: usize,
    vm: RowVm,
    theme: &Theme,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let overlay_metric = vm.metric.clone();
    let remove_metric = vm.metric.clone();
    let display_metric = vm.metric.clone();
    let overlay_enabled = vm.overlay_enabled;
    let display_type = vm.display_type;
    let percentage_selected = display_type == DisplayType::Percentage;

    let progress = match vm.progress {
        Some(progress) => {
            let height = if matches!(progress, ProgressDisplay::Dual { .. }) {
                6.
            } else {
                3.
            };
            progress_visual(progress, theme, height)
        }
        None => div().h(px(3.)).w_full(),
    };

    div()
        .id(("metric-row", index))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .p(px(12.))
        .rounded(px(8.))
        .bg(theme.row_bg)
        .border_1()
        .border_color(theme.row_border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .min_w_0()
                        .child(status_dot(vm.dot, 8.))
                        .child(
                            div()
                                .min_w_0()
                                .font_family(MONO_FONT)
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .truncate()
                                .child(vm.metric.clone()),
                        )
                        .when(vm.overlay_enabled, |this| {
                            this.child(chip(
                                ("overlay-chip", index),
                                "叠加中",
                                theme.accent,
                                theme.selected_bg,
                            ))
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(if vm.detail_is_error {
                            theme.danger
                        } else {
                            theme.text_muted
                        })
                        .truncate()
                        .child(vm.detail.clone()),
                ),
        )
        .child(
            div()
                .w(px(176.))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(4.))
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
                                .text_size(px(15.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(vm.value_color)
                                .truncate()
                                .child(vm.value.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(10.5))
                                .text_color(vm.sub_color)
                                .child(vm.value_sub.clone()),
                        ),
                )
                .child(progress),
        )
        .child(
            div()
                .id(("overlay-btn", index))
                .h(px(34.))
                .px(px(10.))
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .rounded(px(6.))
                .bg(if overlay_enabled {
                    theme.selected_bg
                } else {
                    theme.control_bg
                })
                .border_1()
                .border_color(if overlay_enabled {
                    theme.accent
                } else {
                    theme.control_border
                })
                .hover(|style| style.bg(theme.control_hover))
                .active(|style| style.opacity(0.86))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_overlay(overlay_metric.clone(), window, cx);
                }))
                .child(icon(
                    ICON_LAYERS,
                    if overlay_enabled {
                        theme.accent
                    } else {
                        theme.text_secondary
                    },
                    14.,
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if overlay_enabled {
                            theme.accent
                        } else {
                            theme.text
                        })
                        .child("Metric叠加"),
                ),
        )
        .child(
            div()
                .id(("display-btn", index))
                .h(px(34.))
                .px(px(10.))
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .rounded(px(6.))
                .bg(if percentage_selected {
                    theme.selected_bg
                } else {
                    theme.control_bg
                })
                .border_1()
                .border_color(if percentage_selected {
                    theme.accent
                } else {
                    theme.control_border
                })
                .hover(|style| style.bg(theme.control_hover))
                .active(|style| style.opacity(0.86))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_display(&display_metric, cx);
                }))
                .child(icon(
                    ICON_CHART,
                    if percentage_selected {
                        theme.accent
                    } else {
                        theme.text_secondary
                    },
                    14.,
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if percentage_selected {
                            theme.accent
                        } else {
                            theme.text
                        })
                        .child(format!("显示：{}", display_type.label())),
                ),
        )
        .child(
            subtle_icon_button(
                ("remove-btn", index),
                ICON_TRASH,
                theme.text_muted,
                theme.danger_hover_bg,
                34.,
                16.,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.remove_metric(&remove_metric, cx);
            })),
        )
        .into_any_element()
}

fn row_vm(item: &MetricItem, state: &AppState, now: Instant, theme: &Theme) -> RowVm {
    let metric = item.metric.clone();
    let overlay = &item.overlay;
    let display_type = item.display_type;
    let percent_progress =
        percentage_progress(&item.metric, overlay, &state.values, state.updated_at, now);
    let percent_progress = if display_type == DisplayType::Percentage {
        percent_progress
    } else {
        None
    };

    match evaluate_overlay(overlay, &state.values, state.updated_at, now) {
        OverlayDisplay::Disabled => match raw_state(state, &item.metric) {
            RawState::Unconfigured => RowVm {
                metric,
                display_type,
                detail: "请先配置 Prometheus 服务器".into(),
                detail_is_error: false,
                value: "—".into(),
                value_sub: "未连接".into(),
                value_color: theme.text_secondary,
                sub_color: theme.text_muted,
                progress: None,
                overlay_enabled: false,
                dot: theme.text_muted,
            },
            RawState::Loading => RowVm {
                metric,
                display_type,
                detail: "原始指标 · 等待首次刷新".into(),
                detail_is_error: false,
                value: "—".into(),
                value_sub: "加载中".into(),
                value_color: theme.text_secondary,
                sub_color: theme.text_muted,
                progress: None,
                overlay_enabled: false,
                dot: theme.accent,
            },
            RawState::Value {
                formatted,
                series_count,
            } => RowVm {
                metric,
                display_type,
                detail: if series_count > 1 {
                    format!("原始指标 · {series_count} 条序列求和")
                } else {
                    "原始指标 · 每 10 秒自动刷新".into()
                },
                detail_is_error: false,
                value: formatted,
                value_sub: if series_count > 1 {
                    format!("{series_count} 条序列")
                } else {
                    "原始值".into()
                },
                value_color: theme.text,
                sub_color: theme.text_muted,
                progress: percent_progress,
                overlay_enabled: false,
                dot: theme.success,
            },
            RawState::NoData => RowVm {
                metric,
                display_type,
                detail: "Prometheus 当前没有返回该指标的数据".into(),
                detail_is_error: false,
                value: "—".into(),
                value_sub: "无数据".into(),
                value_color: theme.text_secondary,
                sub_color: theme.warning,
                progress: None,
                overlay_enabled: false,
                dot: theme.warning,
            },
            RawState::Error(err) => RowVm {
                metric,
                display_type,
                detail: err.to_string(),
                detail_is_error: true,
                value: "—".into(),
                value_sub: "获取失败".into(),
                value_color: theme.danger,
                sub_color: theme.danger,
                progress: None,
                overlay_enabled: false,
                dot: theme.danger,
            },
        },
        OverlayDisplay::Incomplete { reason } => RowVm {
            metric,
            display_type,
            detail: format!("{reason} · 点击右侧 Metric叠加 完成配置"),
            detail_is_error: false,
            value: "—".into(),
            value_sub: "叠加未完成".into(),
            value_color: theme.text_secondary,
            sub_color: theme.warning,
            progress: Some(ProgressDisplay::Single { fraction: 0.0 }),
            overlay_enabled: true,
            dot: theme.warning,
        },
        OverlayDisplay::Loading => RowVm {
            metric,
            display_type,
            detail: format!("叠加字段 {} · 等待数据", overlay.field.trim()),
            detail_is_error: false,
            value: "—".into(),
            value_sub: "加载中".into(),
            value_color: theme.text_secondary,
            sub_color: theme.text_muted,
            progress: Some(ProgressDisplay::Single { fraction: 0.0 }),
            overlay_enabled: true,
            dot: theme.accent,
        },
        OverlayDisplay::NoData => RowVm {
            metric,
            display_type,
            detail: format!("叠加字段 {} 暂无数据", overlay.field.trim()),
            detail_is_error: false,
            value: "—".into(),
            value_sub: "无数据".into(),
            value_color: theme.text_secondary,
            sub_color: theme.warning,
            progress: Some(ProgressDisplay::Single { fraction: 0.0 }),
            overlay_enabled: true,
            dot: theme.warning,
        },
        OverlayDisplay::Error(err) => RowVm {
            metric,
            display_type,
            detail: format!("叠加字段 {}：{err}", overlay.field.trim()),
            detail_is_error: true,
            value: "—".into(),
            value_sub: "获取失败".into(),
            value_color: theme.danger,
            sub_color: theme.danger,
            progress: Some(ProgressDisplay::Single { fraction: 0.0 }),
            overlay_enabled: true,
            dot: theme.danger,
        },
        OverlayDisplay::Ready(remaining) => RowVm {
            metric,
            display_type,
            detail: format!(
                "叠加字段 {} · 总时间 {} 秒",
                overlay.field.trim(),
                overlay.total_seconds.unwrap_or(0)
            ),
            detail_is_error: false,
            value: format!("剩余 {}", remaining.remaining_text),
            value_sub: format!("已过 {:.0}%", remaining.elapsed_pct),
            value_color: theme.text,
            sub_color: theme.text_muted,
            progress: percent_progress.or(Some(ProgressDisplay::Single {
                fraction: remaining.elapsed_pct / 100.0,
            })),
            overlay_enabled: true,
            dot: theme.success,
        },
    }
}
