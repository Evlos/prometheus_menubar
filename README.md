<div align="center">

# Prometheus Menubar

**把 Prometheus 指标留在桌面上 —— 原生 Rust + GPUI 打造的实时监控悬浮条**

[![Build](https://github.com/Evlos/prometheus_menubar/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/Evlos/prometheus_menubar/actions/workflows/build.yml)
[![License](https://img.shields.io/badge/license-MIT-2ea44f.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.85%2B-f74c00.svg?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-0b7285.svg)](#平台支持)

</div>

Prometheus Menubar 是一款轻量、原生、常驻系统托盘的 Prometheus 指标伴侣。它把关键指标以无边框悬浮条的形式固定在屏幕角落，支持数值与百分比两种展示方式，并可通过「Metric 叠加」把任意指标换算成直观的剩余时间与双进度条。界面由 GPUI 自绘，跟随系统深浅色外观，不依赖 WebView。

## 核心能力

| 能力 | 说明 |
| --- | --- |
| 托盘常驻 | 启动后仅驻留系统托盘，不占用桌面；双击托盘图标打开设置，右键菜单提供「立即刷新」与「退出」 |
| 悬浮指标条 | 无边框悬浮条每 10 秒同步 Prometheus 数据；多指标自动排成多列，超过 4 项自动换行 |
| 指标搜索 | 输入关键字即时补全，支持 `↑` / `↓` 选择、回车添加，也可直接点击候选 |
| 显示模式 | 每条指标可在「数值」与「百分比」之间一键切换，百分比使用进度条呈现 |
| Metric 叠加 | 将任意指标的剩余秒数字段转换为剩余时长、时间进度与双进度条 |
| 悬浮窗设置 | 独立设置窗口统一管理显示开关、四角停靠与 20%–100% 透明度 |
| 托盘指标 | 悬浮窗关闭时，托盘图标显示最近添加指标的数值，并用底部时间进度条与背景色反映剩余进度 |
| 原生体验 | Rust + GPUI 自绘，Windows 11 下使用 Mica 背景与 Fluent 风格控件 |

## 功能详解

### 托盘与窗口

- 默认只显示托盘图标，不弹出主窗口；悬浮条默认关闭，且没有添加指标时不会创建窗口。
- **双击托盘图标**打开主设置窗口；右键菜单可「立即刷新」或「退出」。
- 主设置窗口右上角提供 **「悬浮窗设置」** 入口。
- 双击悬浮条可快速回到主设置窗口。

### 托盘指标

当悬浮窗未启用时，托盘图标会自动显示**最近添加的一个指标**的数据；启用悬浮窗后恢复品牌图标。

- **文本**：始终显示指标值。百分比显示取指标自身的剩余百分比（例如 `87%`）；数值显示展示指标值（大数值缩写为 `K` / `M` / `G` / `T`）。
- **底部进度条**：启用「剩余时间」叠加时，图标底部显示 2px 高的时间进度条，按已过时间占比（`已过时间 ÷ 总时间`）填充，每秒更新。
- **背景色**：按剩余百分比渐变，100% 为粉色、0% 为绿色；百分比显示使用指标自身的剩余百分比，数值显示启用叠加时使用剩余时间占比，其余情况保持品牌橙色。
- 图标每秒刷新；悬停可查看完整指标名、原始数值与叠加详情；数据不可用时显示 `--`。

### 数据接入

- 在设置中填写 Prometheus 服务器地址并点击「保存并连接」，例如 `http://localhost:9090`。
- 指标名通过 `/api/v1/label/__name__/values` 拉取；指标值通过 `/api/v1/query?query=<metric>` 查询。
- 连接成功后自动刷新，**每 10 秒轮询一次**；多条时间序列的向量结果会求和显示，并标注序列数。
- 连接状态、错误信息与最近刷新时间会在设置窗口实时反馈。

### 指标与显示

- 通过关键字搜索并添加指标；列表支持单项删除；最近添加的指标同时用于托盘图标显示。
- 每条指标的 **「显示：数值 / 百分比」** 按钮可切换展示类型：
  - **数值**：显示指标数字；启用叠加时同时显示剩余时间。
  - **百分比**：用进度条替代数字。普通指标按 0–100% 绘制单条进度条；叠加「剩余时间」时绘制双进度条（配额已用 + 已过时间）。

### 悬浮窗个性化

点击主设置窗口右上角的 **「悬浮窗设置」**，可在独立窗口中调整：

- **显示开关**：控制悬浮条是否启用（至少添加一个指标后才会出现）。
- **停靠位置**：支持 `左上角`、`右上角`、`左下角`、`右下角` 四个角落，修改后立即生效。
- **透明度**：范围 20%–100%，以 5% 为步进；拖动滑块即可实时预览。

> 所有更改自动保存并立即生效。

### Metric 叠加与剩余时间

在设置列表中点击任意指标的 **「Metric叠加」** 按钮打开叠加配置窗口：

- 顶部开关控制是否启用叠加；
- 搜索并保存叠加字段（该字段的值被视为**剩余秒数**）；
- 选择叠加方式「剩余时间」并填写总时间（秒），例如 5 小时填写 `18000`；
- 实时预览剩余时长、进度与双进度条；悬浮条上显示每秒更新的本地倒计时或进度。

计算方式：

```text
剩余时长：字段值在每次拉取时记录时间，随后每秒本地递减
已过时间占比 = clamp((总时间 − 剩余秒数) ÷ 总时间, 0%, 100%)
```

剩余时长格式包括 `45s`、`26m`、`5h`、`4h24m`、`7d`、`1d2h` 等紧凑形式。

当显示类型为百分比且启用了「剩余时间」叠加时：

- 配额已用进度条 = `100% − 指标百分比`（原指标表示剩余百分比）；
- 已过时间进度条从已用部分之后延伸至时间占比；
- 两条进度条共用同一轨道，并在悬浮条中实时更新。

### 外观与配置

- 界面使用 GPUI 自绘，自动跟随系统深色 / 浅色外观。
- Windows 11 下设置、叠加配置与悬浮窗设置窗口使用 Mica 背景，采用 Segoe UI Variable 字体与 Fluent 风格控件。
- 配置以 JSON 形式自动保存：
  - Windows：`%APPDATA%\PrometheusMenubar\config.json`
  - macOS / Linux：`$XDG_CONFIG_HOME/prometheus-menubar/config.json`，未设置时使用 `~/.config/prometheus-menubar/config.json`

## 工作方式

```mermaid
flowchart LR
    P["Prometheus HTTP API"] -->|"每 10 秒轮询"| N["network.rs"]
    N --> S["model.rs · AppState"]
    S --> B["bar.rs · 悬浮条"]
    S --> M["settings.rs · 主设置窗口"]
    S --> O["overlay.rs · Metric 叠加"]
    S --> F["bar_settings.rs · 悬浮窗设置"]
    S -->|"悬浮窗关闭时的最近指标"| T["tray.rs · 托盘与指标图标"]
    T --> M
    F -->|"开关 / 位置 / 透明度"| B
```

## 快速开始

### 直接运行

从 [GitHub Actions](https://github.com/Evlos/prometheus_menubar/actions/workflows/build.yml) 下载对应平台的构建产物：

- Windows：`prometheus-menubar-windows-x64`
- macOS：`prometheus-menubar-macos-arm64` / `prometheus-menubar-macos-x64`
- Linux：`prometheus-menubar-linux-x64`

也可以克隆仓库后直接运行：

```bash
cargo run
```

### 从源码构建

要求：Rust 1.85+（Edition 2024）。

```bash
cargo build --release
cargo test
```

Windows 产物位于 `target\release\prometheus-menubar.exe`；macOS / Linux 产物位于 `target/release/prometheus-menubar`。

Linux 构建还需要 Wayland / X11、fontconfig 与 FreeType 开发包；GitHub Actions 工作流中已包含完整的依赖安装步骤。

### 首次使用

1. 启动程序，托盘出现图标；双击托盘打开主设置窗口。
2. 填写 Prometheus 地址并点击「保存并连接」，随后搜索并添加需要监控的指标。
3. 点击右上角「悬浮窗设置」，打开悬浮窗开关并选择停靠角落、调整透明度。
4. 按需为指标切换「数值 / 百分比」，或打开「Metric叠加」配置剩余时间。

## 平台支持

| 平台 | 状态 | 说明 |
| --- | --- | --- |
| Windows 10 / 11 (x64) | 完整支持 | 系统托盘、WinHTTP、Win32 窗口停靠与置顶、Mica 背景 |
| macOS (Apple Silicon / Intel) | 支持构建 | 设置窗口、悬浮条、四角停靠、透明度与指标查询；启动时自动打开设置窗口 |
| Linux (x64) | 支持构建 | 设置窗口、悬浮条、四角停靠、透明度与指标查询；需要可用的 Wayland 或 X11 图形会话 |

> 系统托盘集成使用 Windows 原生能力；在 macOS / Linux 上程序启动后会直接打开设置窗口。

## 持续集成

推送代码后，GitHub Actions 会自动执行 `.github/workflows/build.yml`：

- 在 Windows 上运行单元测试；
- 构建 Windows x64、macOS（Apple Silicon / Intel）与 Linux x64 的 release 可执行文件；
- 将每个平台的产物上传为 Actions Artifacts，可随时下载。

支持推送到 `main`、推送 `v*` 标签、Pull Request 以及手动触发。

## 项目结构

```text
src/
├── main.rs            程序入口
├── app_controller.rs  窗口与应用生命周期协调
├── model.rs           配置、状态与剩余时间计算
├── network.rs         轮询与 HTTP 传输
├── bar.rs             悬浮条渲染
├── bar_settings.rs    悬浮窗设置窗口
├── settings.rs        主设置窗口
├── overlay.rs         Metric 叠加配置窗口
├── tray.rs            系统托盘
├── platform.rs        原生窗口集成
├── theme.rs           深色 / 浅色主题
├── ui.rs              通用 UI 组件
└── text_input.rs      文本输入与补全控件
```

## License

[MIT](LICENSE) © 2026 Evlos
