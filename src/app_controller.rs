use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, Entity, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, point, prelude::*, px, size,
};

use crate::bar::{BAR_MARGIN_X, BAR_MARGIN_Y, BarView, bar_layout};
use crate::bar_settings::BarSettingsView;
use crate::model::{AppEvent, AppState, BarPosition, TrayEvent, tray_indicator};
use crate::network;
use crate::overlay::OverlayView;
use crate::platform;
use crate::settings::SettingsView;
use crate::tray::{self, TrayContent, TrayHandle};

pub const SETTINGS_SIZE: (f32, f32) = (1000.0, 720.0);
pub const OVERLAY_SIZE: (f32, f32) = (540.0, 720.0);
pub const BAR_SETTINGS_SIZE: (f32, f32) = (540.0, 620.0);

#[derive(Clone, Default)]
pub struct WindowSlots {
    pub settings: Rc<RefCell<Option<AnyWindowHandle>>>,
    pub overlay: Rc<RefCell<Option<AnyWindowHandle>>>,
    pub bar: Rc<RefCell<Option<AnyWindowHandle>>>,
    pub bar_settings: Rc<RefCell<Option<AnyWindowHandle>>>,
    pub bar_layout_key: Rc<Cell<(u32, u32, BarPosition)>>,
}

pub fn start_app(cx: &mut App) {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (event_tx, event_rx) = async_channel::unbounded();

    let state = cx.new(|_| AppState::new(cmd_tx));
    network::spawn_network_worker(cmd_rx, event_tx.clone());

    let slots = WindowSlots::default();
    let tray_slot: Rc<RefCell<Option<TrayHandle>>> = Rc::new(RefCell::new(None));

    match tray::spawn(event_tx.clone()) {
        Ok(handle) => {
            *tray_slot.borrow_mut() = Some(handle);
        }
        Err(err) => {
            eprintln!("failed to create tray icon: {err}");
        }
    }
    let tray_available = tray_slot.borrow().is_some();

    // Taskbar metric strip: created on demand, only while metrics are configured.
    // A serialized coordinator avoids racing window creation when metrics change quickly.
    let (bar_sync_tx, bar_sync_rx) = async_channel::unbounded::<()>();
    let observe_tx = bar_sync_tx.clone();
    cx.observe(&state, move |_, _| {
        let _ = observe_tx.try_send(());
    })
    .detach();

    let bar_state = state.clone();
    let bar_slots = slots.clone();
    cx.spawn(async move |cx| {
        sync_bar_window(cx, &bar_state, &bar_slots).await;
        while bar_sync_rx.recv().await.is_ok() {
            sync_bar_window(cx, &bar_state, &bar_slots).await;
        }
    })
    .detach();

    // Tray indicator: reflect the latest metric whenever the floating bar is off.
    if tray_available {
        let tray_state = state.clone();
        let tray_slot_ui = tray_slot.clone();
        cx.spawn(async move |cx| {
            let mut last_content = TrayContent::Brand;
            loop {
                let content = cx.update(|cx| {
                    let state = tray_state.read(cx);
                    match tray_indicator(
                        &state.config,
                        &state.values,
                        state.updated_at,
                        Instant::now(),
                    ) {
                        Some(indicator) => TrayContent::Indicator {
                            text: indicator.text,
                            tooltip: indicator.tooltip,
                            time_progress: indicator.time_progress,
                            remaining_percent: indicator.remaining_percent,
                        },
                        None => TrayContent::Brand,
                    }
                });
                if content != last_content {
                    if let Some(tray) = tray_slot_ui.borrow().as_ref() {
                        tray.set_content(content.clone());
                    }
                    last_content = content;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();
    }

    // Startup / terminate cleanup.
    let quit_tray = tray_slot.clone();
    cx.on_app_quit(move |_| {
        if let Some(mut tray) = quit_tray.borrow_mut().take() {
            tray.shutdown();
        }
        async {}
    })
    .detach();

    state.update(cx, |state, cx| state.sync_initial(cx));

    if !tray_available {
        let fallback_state = state.clone();
        let fallback_slots = slots.clone();
        cx.spawn(async move |cx| {
            open_settings_window(cx, fallback_state, fallback_slots).await;
        })
        .detach();
    }

    let ev_state = state.clone();
    let ev_slots = slots.clone();
    let ev_tray = tray_slot.clone();
    cx.spawn(async move |cx| {
        while let Ok(event) = event_rx.recv().await {
            match event {
                AppEvent::Tray(TrayEvent::OpenSettings) => {
                    open_settings_window(cx, ev_state.clone(), ev_slots.clone()).await;
                }
                AppEvent::Tray(TrayEvent::Refresh) => {
                    let _ = ev_state.update(cx, |state, cx| state.refresh_now(cx));
                }
                AppEvent::Tray(TrayEvent::Quit) => {
                    if let Some(mut tray) = ev_tray.borrow_mut().take() {
                        tray.shutdown();
                    }
                    cx.update(|cx| cx.quit());
                    break;
                }
                AppEvent::Names { url, result } => {
                    let _ = ev_state.update(cx, |state, cx| state.apply_names(url, result, cx));
                }
                AppEvent::Values { url, results } => {
                    let _ = ev_state.update(cx, |state, cx| state.apply_values(url, results, cx));
                }
            }
        }
    })
    .detach();
}

async fn sync_bar_window(cx: &mut AsyncApp, state: &Entity<AppState>, slots: &WindowSlots) {
    let (count, position) = cx.update(|cx| {
        let state = state.read(cx);
        let count = if state.config.show_bar {
            state.config.metrics.len()
        } else {
            0
        };
        (count, state.config.bar_position)
    });
    let existing = slots.bar.borrow().clone();
    let empty_key = (0, 0, BarPosition::default());

    if count == 0 {
        if let Some(handle) = existing {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        *slots.bar.borrow_mut() = None;
        slots.bar_layout_key.set(empty_key);
        return;
    }

    let layout = bar_layout(count);
    let layout_key = (layout.window_width as u32, layout.window_height as u32, position);
    if let Some(handle) = existing {
        if slots.bar_layout_key.get() == layout_key {
            return;
        }
        // Recreate rather than resize in place: GPUI's root layout is tied to the
        // OS window size at creation, and a borderless popup re-created with the
        // exact bounds always lays out cleanly.
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        *slots.bar.borrow_mut() = None;
        slots.bar_layout_key.set(empty_key);
    }
    let bounds = cx.update(|cx| {
        let window_size = size(px(layout.window_width), px(layout.window_height));
        if let Some(display) = cx.primary_display() {
            let visible = display.visible_bounds();
            let x = if position.is_left() {
                visible.left() + px(BAR_MARGIN_X)
            } else {
                visible.right() - px(layout.window_width) - px(BAR_MARGIN_X)
            };
            let y = if position.is_top() {
                visible.top() + px(BAR_MARGIN_Y)
            } else {
                visible.bottom() - px(layout.window_height) - px(BAR_MARGIN_Y)
            };
            Bounds::new(point(x, y), window_size)
        } else {
            Bounds::centered(None, window_size, cx)
        }
    });
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    let build_state = state.clone();
    let build_slots = slots.clone();
    let opened = cx
        .open_window(options, move |window, cx| {
            cx.new(|cx| BarView::new(build_state, build_slots, window, cx))
        })
        .await;
    match opened {
        Ok(handle) => {
            let any: AnyWindowHandle = handle.into();
            *slots.bar.borrow_mut() = Some(any);
            slots.bar_layout_key.set(layout_key);
            let _ = any.update(cx, |_, window, _| {
                if let Some(hwnd) = platform::configure_bar_window(window) {
                    platform::position_bar_window(
                        hwnd,
                        position,
                        layout.window_width,
                        layout.window_height,
                        window.scale_factor(),
                        BAR_MARGIN_X,
                        BAR_MARGIN_Y,
                    );
                }
                window.refresh();
            });
        }
        Err(err) => {
            eprintln!("failed to open taskbar bar window: {err:#}");
        }
    }
}

pub async fn open_settings_window(
    cx: &mut AsyncApp,
    state: Entity<AppState>,
    slots: WindowSlots,
) -> bool {
    let existing = slots.settings.borrow().clone();
    if let Some(any) = existing {
        if let Some(handle) = any.downcast::<SettingsView>()
            && handle
                .update(cx, |view, window, cx| {
                    view.on_activated(window, cx);
                    window.activate_window();
                    cx.activate(true);
                })
                .is_ok()
        {
            return true;
        }
        *slots.settings.borrow_mut() = None;
    }

    let window_size = size(px(SETTINGS_SIZE.0), px(SETTINGS_SIZE.1));
    let bounds = cx.update(|cx| Bounds::centered(None, window_size, cx));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("Prometheus Menubar 设置".into()),
            ..Default::default()
        }),
        window_background: WindowBackgroundAppearance::MicaBackdrop,
        is_resizable: true,
        is_minimizable: true,
        window_min_size: Some(size(px(760.), px(600.))),
        ..Default::default()
    };

    let build_state = state.clone();
    let build_slots = slots.clone();
    match cx
        .open_window(options, move |window, cx| {
            let view = cx.new(|cx| SettingsView::new(build_state, build_slots, window, cx));
            view.update(cx, |view, cx| view.focus_initial(window, cx));
            view
        })
        .await
    {
        Ok(handle) => {
            *slots.settings.borrow_mut() = Some(handle.into());
            cx.update(|cx| cx.activate(true));
            true
        }
        Err(err) => {
            eprintln!("failed to open settings window: {err:#}");
            false
        }
    }
}

pub async fn open_bar_settings_window(
    cx: &mut AsyncApp,
    state: Entity<AppState>,
    slots: WindowSlots,
) -> bool {
    let existing = slots.bar_settings.borrow().clone();
    if let Some(any) = existing {
        if let Some(handle) = any.downcast::<BarSettingsView>()
            && handle
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    cx.activate(true);
                })
                .is_ok()
        {
            return true;
        }
        *slots.bar_settings.borrow_mut() = None;
    }

    let window_size = size(px(BAR_SETTINGS_SIZE.0), px(BAR_SETTINGS_SIZE.1));
    let bounds = cx.update(|cx| Bounds::centered(None, window_size, cx));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("悬浮窗设置".into()),
            ..Default::default()
        }),
        window_background: WindowBackgroundAppearance::MicaBackdrop,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };

    let build_state = state.clone();
    match cx
        .open_window(options, move |window, cx| {
            let view = cx.new(|cx| BarSettingsView::new(build_state, window, cx));
            view.update(cx, |view, cx| view.focus_initial(window, cx));
            view
        })
        .await
    {
        Ok(handle) => {
            *slots.bar_settings.borrow_mut() = Some(handle.into());
            cx.update(|cx| cx.activate(true));
            true
        }
        Err(err) => {
            eprintln!("failed to open floating bar settings window: {err:#}");
            false
        }
    }
}

pub async fn open_overlay_window(
    cx: &mut AsyncApp,
    state: Entity<AppState>,
    slots: WindowSlots,
    metric: String,
    anchor: Option<Bounds<gpui::Pixels>>,
) {
    let existing = slots.overlay.borrow().clone();
    if let Some(any) = existing {
        if let Some(handle) = any.downcast::<OverlayView>()
            && handle
                .update(cx, |view, window, cx| {
                    view.set_metric(metric.clone(), window, cx);
                    window.activate_window();
                    cx.activate(true);
                })
                .is_ok()
        {
            return;
        }
        *slots.overlay.borrow_mut() = None;
    }

    let overlay_size = size(px(OVERLAY_SIZE.0), px(OVERLAY_SIZE.1));
    let bounds = match anchor {
        Some(anchor) => {
            let top_left = point(
                anchor.center().x - overlay_size.width / 2.0,
                anchor.center().y - overlay_size.height / 2.0,
            );
            Bounds::new(top_left, overlay_size)
        }
        None => cx.update(|cx| Bounds::centered(None, overlay_size, cx)),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(format!("Metric叠加 · {metric}").into()),
            ..Default::default()
        }),
        window_background: WindowBackgroundAppearance::MicaBackdrop,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };

    let build_state = state.clone();
    let build_metric = metric.clone();
    match cx
        .open_window(options, move |window, cx| {
            let view = cx.new(|cx| OverlayView::new(build_state, build_metric, window, cx));
            view.update(cx, |view, cx| view.focus_initial(window, cx));
            view
        })
        .await
    {
        Ok(handle) => {
            *slots.overlay.borrow_mut() = Some(handle.into());
            cx.update(|cx| cx.activate(true));
        }
        Err(err) => {
            eprintln!("failed to open overlay window: {err:#}");
        }
    }
}
