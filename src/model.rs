use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use gpui::Context;
use serde::{Deserialize, Serialize};

pub const POLL_INTERVAL: Duration = Duration::from_secs(10);

pub const BAR_OPACITY_MIN: f32 = 0.2;
pub const BAR_OPACITY_MAX: f32 = 1.0;
pub const BAR_OPACITY_STEP: f32 = 0.05;

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BarPosition {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl BarPosition {
    pub const ALL: [BarPosition; 4] = [
        BarPosition::TopLeft,
        BarPosition::TopRight,
        BarPosition::BottomLeft,
        BarPosition::BottomRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BarPosition::TopLeft => "左上角",
            BarPosition::TopRight => "右上角",
            BarPosition::BottomLeft => "左下角",
            BarPosition::BottomRight => "右下角",
        }
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub prometheus_url: String,
    /// The floating taskbar strip starts hidden; users enable it from the
    /// floating bar settings window.
    pub show_bar: bool,
    pub bar_position: BarPosition,
    pub bar_opacity: f32,
    pub metrics: Vec<MetricItem>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            prometheus_url: String::new(),
            show_bar: false,
            bar_position: BarPosition::BottomRight,
            bar_opacity: BAR_OPACITY_MAX,
            metrics: Vec::new(),
        }
    }
}

fn clamp_bar_opacity(opacity: f32) -> f32 {
    if opacity.is_finite() {
        opacity.clamp(BAR_OPACITY_MIN, BAR_OPACITY_MAX)
    } else {
        BAR_OPACITY_MAX
    }
}

/// Clamps an opacity to the supported range and snaps it to the slider step.
pub fn normalize_bar_opacity(opacity: f32) -> f32 {
    let clamped = clamp_bar_opacity(opacity);
    let steps = (clamped / BAR_OPACITY_STEP).round();
    (steps * BAR_OPACITY_STEP).clamp(BAR_OPACITY_MIN, BAR_OPACITY_MAX)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MetricItem {
    pub metric: String,
    pub display_type: DisplayType,
    pub overlay: OverlayConfig,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplayType {
    #[default]
    Value,
    Percentage,
}

impl DisplayType {
    pub fn label(self) -> &'static str {
        match self {
            DisplayType::Value => "数值",
            DisplayType::Percentage => "百分比",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            DisplayType::Value => DisplayType::Percentage,
            DisplayType::Percentage => DisplayType::Value,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OverlayConfig {
    pub enabled: bool,
    pub mode: Option<OverlayMode>,
    pub field: String,
    pub total_seconds: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OverlayMode {
    RemainingTime,
}

impl OverlayMode {
    pub fn label(self) -> &'static str {
        match self {
            OverlayMode::RemainingTime => "剩余时间",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            OverlayMode::RemainingTime => {
                "把叠加字段视为剩余秒数，根据总时间计算剩余时长与已过时间进度。"
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Background protocol
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum TrayEvent {
    OpenSettings,
    Refresh,
    Quit,
}

#[derive(Clone, Debug)]
pub enum NetCommand {
    SetConfig {
        url: String,
        fields: Vec<String>,
        reload_names: bool,
    },
    RefreshNow,
}

#[derive(Clone, Debug)]
pub enum MetricValue {
    Value { value: f64, series_count: usize },
    NoData,
    Error(String),
}

#[derive(Clone, Debug)]
pub enum AppEvent {
    Tray(TrayEvent),
    Names {
        url: String,
        result: Result<Vec<String>, String>,
    },
    Values {
        url: String,
        results: Vec<(String, MetricValue)>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NamesState {
    #[default]
    Idle,
    Loading,
    Ready,
    Error(String),
}

// ---------------------------------------------------------------------------
// Config storage
// ---------------------------------------------------------------------------

pub fn config_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return PathBuf::from(appdata)
            .join("PrometheusMenubar")
            .join("config.json");
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg)
            .join("prometheus-menubar")
            .join("config.json");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home)
            .join(".config")
            .join("prometheus-menubar")
            .join("config.json");
    }
    PathBuf::from("prometheus-menubar.json")
}

fn load_config(path: &PathBuf) -> (Config, Option<String>) {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Config>(&text) {
            Ok(config) => (config, None),
            Err(err) => (
                Config::default(),
                Some(format!("配置文件解析失败，已使用默认配置：{err}")),
            ),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Config::default(), None),
        Err(err) => (
            Config::default(),
            Some(format!("配置文件读取失败，已使用默认配置：{err}")),
        ),
    }
}

pub fn normalize_url(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("请输入 Prometheus URL".to_string());
    }
    let mut parsed = url::Url::parse(trimmed)
        .map_err(|_| "URL 格式无效，请输入以 http:// 或 https:// 开头的完整地址".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅支持 http:// 或 https:// 地址".to_string());
    }
    if parsed.host_str().is_none() {
        return Err("URL 缺少主机名".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("暂不支持在 URL 中携带用户名或密码".to_string());
    }
    if parsed.query().is_some() {
        return Err("URL 不应包含查询参数".to_string());
    }
    parsed.set_fragment(None);
    let mut normalized = parsed.to_string();
    while normalized.ends_with('/') {
        normalized.pop();
    }
    Ok(normalized)
}

// ---------------------------------------------------------------------------
// Application state
// ---------------------------------------------------------------------------

pub struct AppState {
    pub config: Config,
    pub config_path: PathBuf,
    pub names: Vec<String>,
    pub names_state: NamesState,
    pub values: HashMap<String, MetricValue>,
    pub updated_at: Option<Instant>,
    pub refreshing: bool,
    pub save_error: Option<String>,
    cmd_tx: Sender<NetCommand>,
}

impl AppState {
    pub fn new(cmd_tx: Sender<NetCommand>) -> Self {
        let path = config_path();
        let (mut config, mut save_error) = load_config(&path);
        config.bar_opacity = normalize_bar_opacity(config.bar_opacity);
        let names_state = if config.prometheus_url.trim().is_empty() {
            NamesState::Idle
        } else {
            NamesState::Loading
        };
        let persistent_error = save_error.take();
        Self {
            config,
            config_path: path,
            names: Vec::new(),
            names_state,
            values: HashMap::new(),
            updated_at: None,
            refreshing: false,
            save_error: persistent_error,
            cmd_tx,
        }
    }

    pub fn fetch_fields(&self) -> Vec<String> {
        let mut fields = BTreeSet::new();
        for item in &self.config.metrics {
            let name = item.metric.trim();
            if !name.is_empty() {
                fields.insert(name.to_string());
            }
            let overlay_field = item.overlay.field.trim();
            if !overlay_field.is_empty() {
                fields.insert(overlay_field.to_string());
            }
        }
        fields.into_iter().collect()
    }

    pub fn item(&self, metric: &str) -> Option<&MetricItem> {
        self.config
            .metrics
            .iter()
            .find(|item| item.metric == metric)
    }

    pub fn has_metric(&self, metric: &str) -> bool {
        self.config.metrics.iter().any(|item| item.metric == metric)
    }

    pub fn save(&mut self) {
        let result = (|| -> std::io::Result<()> {
            if let Some(parent) = self.config_path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)?;
            }
            let json = serde_json::to_string_pretty(&self.config)
                .map_err(|err| std::io::Error::other(err.to_string()))?;
            let temp_path = self.config_path.with_extension("json.tmp");
            fs::write(&temp_path, json)?;
            fs::rename(&temp_path, &self.config_path)
        })();
        self.save_error = result.err().map(|err| format!("配置保存失败：{err}"));
    }

    fn sync(&mut self, cx: &mut Context<Self>, reload_names: bool) {
        let url = self.config.prometheus_url.clone();
        let fields = self.fetch_fields();
        if url.is_empty() || fields.is_empty() {
            self.refreshing = false;
        } else if reload_names || self.updated_at.is_none() {
            self.refreshing = true;
        }
        let _ = self.cmd_tx.send(NetCommand::SetConfig {
            url,
            fields,
            reload_names,
        });
        cx.notify();
    }

    /// Called once after the worker thread has started, to kick off the first load.
    pub fn sync_initial(&mut self, cx: &mut Context<Self>) {
        if self.config.prometheus_url.trim().is_empty() {
            cx.notify();
            return;
        }
        self.sync(cx, false);
    }

    fn persist_and_sync(&mut self, cx: &mut Context<Self>) {
        self.save();
        self.sync(cx, false);
    }

    pub fn connect_url(&mut self, raw: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let normalized = normalize_url(raw)?;
        self.config.prometheus_url = normalized.clone();
        self.names.clear();
        self.names_state = NamesState::Loading;
        self.values.clear();
        self.updated_at = None;
        self.refreshing = !self.fetch_fields().is_empty();
        self.save();
        let fields = self.fetch_fields();
        let _ = self.cmd_tx.send(NetCommand::SetConfig {
            url: normalized,
            fields,
            reload_names: true,
        });
        cx.notify();
        Ok(())
    }

    pub fn refresh_now(&mut self, cx: &mut Context<Self>) {
        if self.config.prometheus_url.trim().is_empty() {
            return;
        }
        self.refreshing = true;
        let _ = self.cmd_tx.send(NetCommand::RefreshNow);
        cx.notify();
    }

    pub fn add_metric(&mut self, metric: &str, cx: &mut Context<Self>) -> bool {
        let metric = metric.trim();
        if metric.is_empty() || self.has_metric(metric) {
            return false;
        }
        self.config.metrics.push(MetricItem {
            metric: metric.to_string(),
            display_type: DisplayType::Value,
            overlay: OverlayConfig::default(),
        });
        self.persist_and_sync(cx);
        true
    }

    pub fn set_show_bar(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.config.show_bar == show {
            return;
        }
        self.config.show_bar = show;
        self.save();
        cx.notify();
    }

    pub fn set_bar_position(&mut self, position: BarPosition, cx: &mut Context<Self>) {
        if self.config.bar_position == position {
            return;
        }
        self.config.bar_position = position;
        self.save();
        cx.notify();
    }

    pub fn set_bar_opacity(&mut self, opacity: f32, cx: &mut Context<Self>) {
        let opacity = normalize_bar_opacity(opacity);
        if (self.config.bar_opacity - opacity).abs() < 0.0005 {
            return;
        }
        self.config.bar_opacity = opacity;
        self.save();
        cx.notify();
    }

    pub fn set_display_type(
        &mut self,
        metric: &str,
        display_type: DisplayType,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(item) = self
            .config
            .metrics
            .iter_mut()
            .find(|item| item.metric == metric)
        else {
            return false;
        };
        if item.display_type == display_type {
            return false;
        }
        item.display_type = display_type;
        self.save();
        cx.notify();
        true
    }

    pub fn remove_metric(&mut self, metric: &str, cx: &mut Context<Self>) -> bool {
        let Some(index) = self
            .config
            .metrics
            .iter()
            .position(|item| item.metric == metric)
        else {
            return false;
        };
        self.config.metrics.remove(index);
        self.persist_and_sync(cx);
        true
    }

    pub fn update_overlay(
        &mut self,
        metric: &str,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut OverlayConfig),
    ) -> bool {
        let Some(item) = self
            .config
            .metrics
            .iter_mut()
            .find(|item| item.metric == metric)
        else {
            return false;
        };
        update(&mut item.overlay);
        self.persist_and_sync(cx);
        true
    }

    pub fn apply_names(
        &mut self,
        url: String,
        result: Result<Vec<String>, String>,
        cx: &mut Context<Self>,
    ) {
        if url != self.config.prometheus_url {
            return;
        }
        match result {
            Ok(mut names) => {
                names.sort_by(|a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()));
                names.dedup();
                self.names = names;
                self.names_state = NamesState::Ready;
            }
            Err(err) => {
                self.names_state = NamesState::Error(err);
            }
        }
        cx.notify();
    }

    pub fn apply_values(
        &mut self,
        url: String,
        results: Vec<(String, MetricValue)>,
        cx: &mut Context<Self>,
    ) {
        if url != self.config.prometheus_url {
            return;
        }
        self.values = results.into_iter().collect();
        self.updated_at = Some(Instant::now());
        self.refreshing = false;
        cx.notify();
    }
}

// ---------------------------------------------------------------------------
// Metric autocomplete
// ---------------------------------------------------------------------------

/// Case-insensitive "contains" search, with prefix matches ranked first.
pub fn search_metric_names<'a>(names: &'a [String], query: &str) -> Vec<&'a str> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }

    let mut matches: Vec<(u8, usize, &'a str)> = names
        .iter()
        .filter_map(|name| {
            let lower = name.to_ascii_lowercase();
            let position = lower.find(&query)?;
            let rank = if position == 0 { 0 } else { 1 };
            Some((rank, position, name.as_str()))
        })
        .collect();
    matches.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.to_ascii_lowercase().cmp(&b.2.to_ascii_lowercase()))
    });
    matches.into_iter().map(|(_, _, name)| name).collect()
}

// ---------------------------------------------------------------------------
// Value and overlay presentation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum RawState<'a> {
    Unconfigured,
    Loading,
    Value {
        formatted: String,
        series_count: usize,
    },
    NoData,
    Error(&'a str),
}

pub fn raw_state<'a>(state: &'a AppState, metric: &str) -> RawState<'a> {
    if state.config.prometheus_url.trim().is_empty() {
        return RawState::Unconfigured;
    }
    match state.values.get(metric) {
        None => RawState::Loading,
        Some(MetricValue::Value {
            value,
            series_count,
        }) => RawState::Value {
            formatted: format_number(*value),
            series_count: *series_count,
        },
        Some(MetricValue::NoData) => RawState::NoData,
        Some(MetricValue::Error(err)) => RawState::Error(err),
    }
}

#[derive(Clone, Debug)]
pub struct RemainingTime {
    pub remaining_text: String,
    /// Percentage of the configured total window that has already elapsed (0..=100).
    pub elapsed_pct: f32,
}

#[derive(Clone, Debug)]
pub enum OverlayDisplay {
    Disabled,
    Incomplete { reason: &'static str },
    Loading,
    NoData,
    Error(String),
    Ready(RemainingTime),
}

/// A single percentage bar, or two overlaid bars (quota used vs. elapsed time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProgressDisplay {
    Single { fraction: f32 },
    Dual { used: f32, elapsed: f32 },
}

/// Progress bar data when a metric uses the percentage display type.
///
/// A plain metric is treated as its own 0..=100 percentage. When overlaying
/// "remaining time", the quota bar fills by used quota
/// (`100 - remaining_percent`), while the time bar fills by elapsed time and
/// stays visible behind the quota segment.
pub fn percentage_progress(
    metric: &str,
    overlay: &OverlayConfig,
    values: &HashMap<String, MetricValue>,
    updated_at: Option<Instant>,
    now: Instant,
) -> Option<ProgressDisplay> {
    let raw_fraction = match values.get(metric) {
        Some(MetricValue::Value { value, .. }) if value.is_finite() => {
            (*value).clamp(0.0, 100.0) as f32 / 100.0
        }
        _ => return None,
    };
    if !overlay.enabled {
        return Some(ProgressDisplay::Single {
            fraction: raw_fraction,
        });
    }
    match evaluate_overlay(overlay, values, updated_at, now) {
        OverlayDisplay::Ready(remaining) => Some(ProgressDisplay::Dual {
            used: (1.0 - raw_fraction).clamp(0.0, 1.0),
            elapsed: (remaining.elapsed_pct / 100.0).clamp(0.0, 1.0),
        }),
        _ => None,
    }
}

pub fn compute_remaining(
    raw_remaining_secs: f64,
    fetched_at: Option<Instant>,
    total_seconds: u64,
    now: Instant,
) -> RemainingTime {
    let total = total_seconds.max(1) as f64;
    let elapsed_since_fetch = fetched_at
        .map(|at| now.saturating_duration_since(at).as_secs_f64())
        .unwrap_or(0.0);
    let remaining = if raw_remaining_secs.is_finite() {
        (raw_remaining_secs - elapsed_since_fetch).max(0.0)
    } else {
        0.0
    };
    let elapsed = (total - remaining).clamp(0.0, total);
    let elapsed_pct = (elapsed / total * 100.0) as f32;
    RemainingTime {
        remaining_text: format_duration(remaining),
        elapsed_pct,
    }
}

pub fn evaluate_overlay(
    overlay: &OverlayConfig,
    values: &HashMap<String, MetricValue>,
    updated_at: Option<Instant>,
    now: Instant,
) -> OverlayDisplay {
    if !overlay.enabled {
        return OverlayDisplay::Disabled;
    }
    if overlay.field.trim().is_empty() {
        return OverlayDisplay::Incomplete {
            reason: "未选择叠加字段",
        };
    }
    let Some(mode) = overlay.mode else {
        return OverlayDisplay::Incomplete {
            reason: "未选择叠加方式",
        };
    };
    let total = match overlay.total_seconds {
        Some(total) if total > 0 => total,
        _ => {
            return OverlayDisplay::Incomplete {
                reason: "未设置总时间",
            };
        }
    };

    match mode {
        OverlayMode::RemainingTime => match values.get(overlay.field.trim()) {
            None => OverlayDisplay::Loading,
            Some(MetricValue::Value { value, .. }) => {
                OverlayDisplay::Ready(compute_remaining(*value, updated_at, total, now))
            }
            Some(MetricValue::NoData) => OverlayDisplay::NoData,
            Some(MetricValue::Error(err)) => OverlayDisplay::Error(err.clone()),
        },
    }
}

fn trim_decimal(mut text: String) -> String {
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

fn with_thousands_separator(integer: &str) -> String {
    let (sign, digits) = if let Some(rest) = integer.strip_prefix('-') {
        ("-", rest)
    } else {
        ("", integer)
    };
    let mut result = String::with_capacity(integer.len() + integer.len() / 3);
    result.push_str(sign);
    let len = digits.len();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (len - index) % 3 == 0 {
            result.push(',');
        }
        result.push(ch);
    }
    result
}

pub fn format_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value.is_sign_positive() {
            "+Inf".to_string()
        } else {
            "-Inf".to_string()
        };
    }
    if value == 0.0 {
        return "0".to_string();
    }

    let abs = value.abs();
    if abs >= 1e12 || abs < 1e-4 {
        let text = format!("{value:.3e}");
        return text;
    }

    let decimals = if abs >= 1.0 { 2 } else { 4 };
    let formatted = format!("{value:.decimals$}");
    let formatted = trim_decimal(formatted);
    if abs < 1.0 {
        return formatted;
    }
    match formatted.split_once('.') {
        Some((integer, fraction)) => {
            format!("{}.{}", with_thousands_separator(integer), fraction)
        }
        None => with_thousands_separator(&formatted),
    }
}

/// Formats a duration in seconds as a compact human-readable string
/// (for example `4h24m` or `7d`).
pub fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0m".to_string();
    }
    let whole = seconds.floor() as u64;
    if whole < 60 {
        return format!("{}s", whole.max(1));
    }
    let total_minutes = whole / 60;
    if total_minutes < 60 {
        return format!("{}m", total_minutes);
    }
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    if hours < 24 {
        return if minutes == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h{minutes}m")
        };
    }
    let days = hours / 24;
    let rest_hours = hours % 24;
    if rest_hours == 0 {
        format!("{days}d")
    } else {
        format!("{days}d{rest_hours}h")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayIndicator {
    pub text: String,
    pub tooltip: String,
}

fn raw_detail_for_tray(
    config: &Config,
    values: &HashMap<String, MetricValue>,
    metric: &str,
) -> String {
    if config.prometheus_url.trim().is_empty() {
        return "未连接".to_string();
    }
    match values.get(metric) {
        None => "加载中".to_string(),
        Some(MetricValue::NoData) => "无数据".to_string(),
        Some(MetricValue::Error(err)) => format!("获取失败：{err}"),
        Some(MetricValue::Value { .. }) => "无效数值".to_string(),
    }
}

fn overlay_detail_for_tray(display: &OverlayDisplay) -> String {
    match display {
        OverlayDisplay::Disabled => "未启用叠加".to_string(),
        OverlayDisplay::Incomplete { reason } => (*reason).to_string(),
        OverlayDisplay::Loading => "等待叠加字段数据".to_string(),
        OverlayDisplay::NoData => "叠加字段无数据".to_string(),
        OverlayDisplay::Error(err) => format!("叠加字段获取失败：{err}"),
        OverlayDisplay::Ready(_) => String::new(),
    }
}

/// Returns the icon text and tooltip for the tray when the floating bar is off.
///
/// The most recently added metric is used. Percentage display shows the primary
/// progress percentage, switching to the simplified remaining time when the
/// displayed progress reaches 100%; value display shows the overlay result when
/// enabled, otherwise the raw metric value.
pub fn tray_indicator(
    config: &Config,
    values: &HashMap<String, MetricValue>,
    updated_at: Option<Instant>,
    now: Instant,
) -> Option<TrayIndicator> {
    if config.show_bar {
        return None;
    }
    let item = config.metrics.last()?;

    let (text, detail) = if item.display_type == DisplayType::Percentage {
        match percentage_progress(&item.metric, &item.overlay, values, updated_at, now) {
            Some(ProgressDisplay::Single { fraction }) => {
                let pct = fraction * 100.0;
                (format!("{pct:.0}%"), format!("{} · {pct:.1}%", item.metric))
            }
            Some(ProgressDisplay::Dual { used, elapsed }) => {
                let remaining = match evaluate_overlay(&item.overlay, values, updated_at, now) {
                    OverlayDisplay::Ready(remaining) => Some(remaining),
                    _ => None,
                };
                let mut detail = format!(
                    "{} · 已用 {:.0}% · 已过 {:.0}%",
                    item.metric,
                    used * 100.0,
                    elapsed * 100.0
                );
                if let Some(remaining) = &remaining {
                    detail.push_str(&format!(" · 剩余 {}", remaining.remaining_text));
                }
                let percentage = format!("{:.0}%", used * 100.0);
                let text = match &remaining {
                    Some(remaining) if percentage == "100%" => {
                        simplify_duration_for_tray(&remaining.remaining_text)
                    }
                    _ => percentage,
                };
                (text, detail)
            }
            None => {
                let overlay = evaluate_overlay(&item.overlay, values, updated_at, now);
                let detail = if !item.overlay.enabled {
                    raw_detail_for_tray(config, values, &item.metric)
                } else {
                    match overlay {
                        OverlayDisplay::Ready(_) => "指标值暂无数据".to_string(),
                        other => overlay_detail_for_tray(&other),
                    }
                };
                ("--".to_string(), format!("{} · {detail}", item.metric))
            }
        }
    } else if item.overlay.enabled {
        match evaluate_overlay(&item.overlay, values, updated_at, now) {
            OverlayDisplay::Ready(remaining) => {
                let text = simplify_duration_for_tray(&remaining.remaining_text);
                let detail = format!(
                    "{} · 剩余 {}（已过 {:.0}%）",
                    item.metric, remaining.remaining_text, remaining.elapsed_pct
                );
                (text, detail)
            }
            other => (
                "--".to_string(),
                format!("{} · {}", item.metric, overlay_detail_for_tray(&other)),
            ),
        }
    } else {
        match values.get(&item.metric) {
            Some(MetricValue::Value { value, .. }) if value.is_finite() => (
                format_tray_value(*value),
                format!("{} · {}", item.metric, format_number(*value)),
            ),
            _ => (
                "--".to_string(),
                format!(
                    "{} · {}",
                    item.metric,
                    raw_detail_for_tray(config, values, &item.metric)
                ),
            ),
        }
    };

    Some(TrayIndicator {
        text,
        tooltip: format!("Prometheus Menubar\n{detail}"),
    })
}

/// Keeps only the leading unit of a duration for the compact tray icon,
/// e.g. `3h24m` -> `3H`, `7d` -> `7D`.
pub fn simplify_duration_for_tray(text: &str) -> String {
    let digits_len = text.chars().take_while(|ch| ch.is_ascii_digit()).count();
    let digits: String = text.chars().take(digits_len).collect();
    match text.chars().nth(digits_len) {
        Some(unit) if !digits.is_empty() && unit.is_ascii_alphabetic() => {
            format!("{digits}{}", unit.to_ascii_uppercase())
        }
        _ => text.to_ascii_uppercase(),
    }
}

/// Formats a raw value into at most a few characters for the tiny tray icon.
pub fn format_tray_value(value: f64) -> String {
    if !value.is_finite() {
        return "--".to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }
    let abs = value.abs();
    if abs >= 1e15 {
        let exp = abs.log10().floor() as i32;
        let mut exponent = exp;
        let mut mantissa = value / 10f64.powi(exp);
        if mantissa.abs() >= 9.5 {
            mantissa = value / 10f64.powi(exp + 1);
            exponent = exp + 1;
        }
        return format!("{mantissa:.0}E{exponent}");
    }
    if abs >= 1e3 {
        let units = ["K", "M", "G", "T"];
        let mut index = 0usize;
        let mut scale = 1e3;
        while index < units.len() - 1 && abs >= scale * 1e3 {
            index += 1;
            scale *= 1e3;
        }
        let mut scaled = value / scale;
        if scaled.abs().round() >= 1000.0 && index < units.len() - 1 {
            index += 1;
            scale *= 1e3;
            scaled = value / scale;
            return format!("{scaled:.0}{}", units[index]);
        }
        let unit = units[index];
        if scaled.abs() >= 10.0 {
            return format!("{scaled:.0}{unit}");
        }
        let text = trim_decimal(format!("{scaled:.1}"));
        if text.len() + unit.len() <= 4 {
            return format!("{text}{unit}");
        }
        return format!("{scaled:.0}{unit}");
    }

    if abs >= 100.0 {
        return format!("{value:.0}");
    }
    if abs >= 10.0 {
        let candidate = trim_decimal(format!("{value:.1}"));
        if candidate.len() <= 4 {
            return candidate;
        }
        return format!("{value:.0}");
    }
    if abs >= 1.0 {
        return trim_decimal(format!("{value:.1}"));
    }
    let candidate = trim_decimal(format!("{value:.2}"));
    let candidate = if candidate.len() <= 4 {
        candidate
    } else {
        trim_decimal(format!("{value:.1}"))
    };
    if candidate.is_empty() || candidate == "-" || candidate == "-0" {
        "0".to_string()
    } else {
        candidate
    }
}

pub fn format_age(updated_at: Option<Instant>, now: Instant) -> String {
    let Some(updated_at) = updated_at else {
        return "尚未更新".to_string();
    };
    let secs = now.saturating_duration_since(updated_at).as_secs();
    match secs {
        0..=4 => "刚刚更新".to_string(),
        5..=59 => format!("{secs} 秒前更新"),
        60..=3599 => format!("{} 分钟前更新", secs / 60),
        _ => format!("{} 小时前更新", secs / 3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_prometheus_urls() {
        assert_eq!(
            normalize_url("  https://prometheus.example.com/  ").unwrap(),
            "https://prometheus.example.com"
        );
        assert_eq!(
            normalize_url("http://localhost:9090/prometheus/").unwrap(),
            "http://localhost:9090/prometheus"
        );
        assert!(normalize_url("").is_err());
        assert!(normalize_url("ftp://example.com").is_err());
        assert!(normalize_url("https://example.com?foo=bar").is_err());
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(0.0), "0m");
        assert_eq!(format_duration(30.0), "30s");
        assert_eq!(format_duration(15843.0), "4h24m");
        assert_eq!(format_duration(18000.0), "5h");
        assert_eq!(format_duration(7.0 * 24.0 * 3600.0), "7d");
    }

    #[test]
    fn computes_remaining_time_overlay() {
        let now = Instant::now();
        let r = compute_remaining(15843.0, Some(now), 18000, now);
        assert_eq!(r.remaining_text, "4h24m");
        assert!((r.elapsed_pct - 11.983_333).abs() < 0.01);

        // The countdown keeps ticking locally between Prometheus polls.
        let later = now + Duration::from_secs(43);
        let r = compute_remaining(15843.0, Some(now), 18000, later);
        assert_eq!(r.remaining_text, "4h23m");

        // Remaining values larger than the configured window clamp progress at 0%.
        let r = compute_remaining(20000.0, Some(now), 18000, now);
        assert_eq!(r.elapsed_pct, 0.0);
    }

    #[test]
    fn evaluates_overlay_configuration_states() {
        let values = HashMap::new();
        let base = OverlayConfig {
            enabled: true,
            mode: Some(OverlayMode::RemainingTime),
            field: "service_quota_5h_reset_seconds".into(),
            total_seconds: Some(18000),
        };
        assert!(matches!(
            evaluate_overlay(
                &OverlayConfig {
                    enabled: false,
                    ..base.clone()
                },
                &values,
                None,
                Instant::now()
            ),
            OverlayDisplay::Disabled
        ));
        assert!(matches!(
            evaluate_overlay(
                &OverlayConfig {
                    field: String::new(),
                    ..base.clone()
                },
                &values,
                None,
                Instant::now()
            ),
            OverlayDisplay::Incomplete { .. }
        ));
        assert!(matches!(
            evaluate_overlay(&base, &values, None, Instant::now()),
            OverlayDisplay::Loading
        ));
        let mut values = HashMap::new();
        values.insert(
            base.field.clone(),
            MetricValue::Value {
                value: 15843.0,
                series_count: 1,
            },
        );
        let now = Instant::now();
        match evaluate_overlay(&base, &values, Some(now), now) {
            OverlayDisplay::Ready(r) => assert_eq!(r.remaining_text, "4h24m"),
            other => panic!("expected ready overlay, got {other:?}"),
        }
    }

    #[test]
    fn search_ranks_prefix_matches_before_substring_matches() {
        let names: Vec<String> = [
            "service_quota_weekly_reset_seconds",
            "pod_service_quota_5h_reset_seconds",
            "service_quota_5h_remaining_percent",
            "up",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let results = search_metric_names(&names, "SERVICE");
        assert_eq!(results.len(), 3);
        assert!(results[0].starts_with("service_"));
        assert!(results[1].starts_with("service_"));
        assert_eq!(results[2], "pod_service_quota_5h_reset_seconds");
        assert!(search_metric_names(&names, "  ").is_empty());
    }

    #[test]
    fn formats_tray_values_and_durations() {
        assert_eq!(format_tray_value(18.0), "18");
        assert_eq!(format_tray_value(15843.717), "16K");
        assert_eq!(format_tray_value(1_260_000.0), "1.3M");
        assert_eq!(format_tray_value(0.126), "0.13");
        assert_eq!(format_tray_value(-2.5), "-2.5");
        assert_eq!(format_tray_value(f64::NAN), "--");
        assert_eq!(simplify_duration_for_tray("3h24m"), "3H");
        assert_eq!(simplify_duration_for_tray("7d"), "7D");
        assert_eq!(simplify_duration_for_tray("45s"), "45S");
        assert_eq!(simplify_duration_for_tray("0m"), "0M");
        assert_eq!(simplify_duration_for_tray("1d2h"), "1D");
    }

    #[test]
    fn tray_indicator_uses_latest_metric_and_display_priority() {
        let now = Instant::now();
        let mut config = Config::default();
        let empty = HashMap::new();
        assert!(tray_indicator(&config, &empty, None, now).is_none());

        config.metrics.push(MetricItem {
            metric: "older".into(),
            ..Default::default()
        });
        config.metrics.push(MetricItem {
            metric: "latest".into(),
            ..Default::default()
        });
        let mut values = HashMap::new();
        values.insert(
            "older".into(),
            MetricValue::Value {
                value: 1.0,
                series_count: 1,
            },
        );
        values.insert(
            "latest".into(),
            MetricValue::Value {
                value: 15843.717,
                series_count: 1,
            },
        );
        let indicator = tray_indicator(&config, &values, Some(now), now).unwrap();
        assert_eq!(indicator.text, "16K");
        assert!(indicator.tooltip.contains("latest"));

        config.metrics.last_mut().unwrap().overlay = OverlayConfig {
            enabled: true,
            mode: Some(OverlayMode::RemainingTime),
            field: "latest_reset_seconds".into(),
            total_seconds: Some(18000),
        };
        values.insert(
            "latest_reset_seconds".into(),
            MetricValue::Value {
                value: 12240.0,
                series_count: 1,
            },
        );
        let indicator = tray_indicator(&config, &values, Some(now), now).unwrap();
        assert_eq!(indicator.text, "3H");

        config.metrics.last_mut().unwrap().display_type = DisplayType::Percentage;
        values.insert(
            "latest".into(),
            MetricValue::Value {
                value: 87.0,
                series_count: 1,
            },
        );
        let indicator = tray_indicator(&config, &values, Some(now), now).unwrap();
        assert_eq!(indicator.text, "13%");

        values.insert(
            "latest".into(),
            MetricValue::Value {
                value: 1.0,
                series_count: 1,
            },
        );
        let indicator = tray_indicator(&config, &values, Some(now), now).unwrap();
        assert_eq!(indicator.text, "99%");

        values.insert(
            "latest".into(),
            MetricValue::Value {
                value: 0.0,
                series_count: 1,
            },
        );
        let indicator = tray_indicator(&config, &values, Some(now), now).unwrap();
        assert_eq!(indicator.text, "3H");
        assert!(indicator.tooltip.contains("已用 100%"));

        values.insert(
            "latest".into(),
            MetricValue::Value {
                value: 87.0,
                series_count: 1,
            },
        );
        config.metrics.last_mut().unwrap().overlay = OverlayConfig::default();
        let indicator = tray_indicator(&config, &values, Some(now), now).unwrap();
        assert_eq!(indicator.text, "87%");

        config.show_bar = true;
        assert!(tray_indicator(&config, &values, Some(now), now).is_none());
    }

    #[test]
    fn formats_metric_values() {
        assert_eq!(format_number(18.0), "18");
        assert_eq!(format_number(15843.717), "15,843.72");
        assert_eq!(format_number(0.125), "0.125");
        assert_eq!(format_number(f64::NAN), "NaN");
    }

    #[test]
    fn bar_and_display_defaults_are_safe_for_legacy_configs() {
        let config: Config = serde_json::from_str(
            r#"{"prometheus_url":"https://prom.example","metrics":[{"metric":"up"}]}"#,
        )
        .unwrap();
        assert!(!config.show_bar);
        assert_eq!(config.bar_position, BarPosition::BottomRight);
        assert_eq!(config.bar_opacity, BAR_OPACITY_MAX);
        assert_eq!(config.metrics[0].display_type, DisplayType::Value);
    }

    #[test]
    fn serializes_floating_bar_settings_and_sanitizes_opacity() {
        let config = Config {
            show_bar: true,
            bar_position: BarPosition::TopLeft,
            bar_opacity: 0.6,
            ..Config::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let restored: Config = serde_json::from_str(&json).unwrap();
        assert!(restored.show_bar);
        assert_eq!(restored.bar_position, BarPosition::TopLeft);
        assert!((restored.bar_opacity - 0.6).abs() < 0.0001);

        assert!((normalize_bar_opacity(0.0) - BAR_OPACITY_MIN).abs() < 0.0001);
        assert!((normalize_bar_opacity(2.5) - BAR_OPACITY_MAX).abs() < 0.0001);
        assert!((normalize_bar_opacity(0.73) - 0.75).abs() < 0.0001);
        assert!((normalize_bar_opacity(f32::NAN) - BAR_OPACITY_MAX).abs() < 0.0001);

        let corners = [
            BarPosition::TopLeft,
            BarPosition::TopRight,
            BarPosition::BottomLeft,
            BarPosition::BottomRight,
        ];
        assert_eq!(BarPosition::ALL, corners);
        assert!(BarPosition::TopLeft.is_top() && BarPosition::TopLeft.is_left());
        assert!(BarPosition::TopRight.is_top() && !BarPosition::TopRight.is_left());
        assert!(!BarPosition::BottomLeft.is_top() && BarPosition::BottomLeft.is_left());
        assert!(!BarPosition::BottomRight.is_top() && !BarPosition::BottomRight.is_left());
    }

    #[test]
    fn computes_percentage_progress_for_raw_and_overlay_metrics() {
        let now = Instant::now();
        let mut values = HashMap::new();
        values.insert(
            "service_quota_5h_remaining_percent".into(),
            MetricValue::Value {
                value: 87.0,
                series_count: 1,
            },
        );
        values.insert(
            "service_quota_5h_reset_seconds".into(),
            MetricValue::Value {
                value: 15750.0,
                series_count: 1,
            },
        );

        let plain = OverlayConfig::default();
        assert_eq!(
            percentage_progress(
                "service_quota_5h_remaining_percent",
                &plain,
                &values,
                Some(now),
                now
            ),
            Some(ProgressDisplay::Single { fraction: 0.87 })
        );

        let overlay = OverlayConfig {
            enabled: true,
            mode: Some(OverlayMode::RemainingTime),
            field: "service_quota_5h_reset_seconds".into(),
            total_seconds: Some(18000),
        };
        match percentage_progress(
            "service_quota_5h_remaining_percent",
            &overlay,
            &values,
            Some(now),
            now,
        ) {
            Some(ProgressDisplay::Dual { used, elapsed }) => {
                assert!((used - 0.13).abs() < 0.0001);
                assert!((elapsed - 0.125).abs() < 0.0001);
            }
            other => panic!("expected dual progress, got {other:?}"),
        }
    }
}
