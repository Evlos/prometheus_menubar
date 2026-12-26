/// Remaining-percentage background endpoints: 100% remaining is pink, 0% green.
#[cfg_attr(not(windows), allow(dead_code))]
const TRAY_FULL_REMAINING: (u8, u8, u8) = (0xD9, 0x4F, 0x9E);
#[cfg_attr(not(windows), allow(dead_code))]
const TRAY_EMPTY_REMAINING: (u8, u8, u8) = (0x28, 0xA8, 0x4B);

/// Interpolates the tray background tint for a remaining percentage.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn tray_tint(remaining_percent: f32) -> (u8, u8, u8) {
    let t = if remaining_percent.is_finite() {
        (remaining_percent / 100.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (r0, g0, b0) = TRAY_EMPTY_REMAINING;
    let (r1, g1, b1) = TRAY_FULL_REMAINING;
    let lerp = |a: u8, b: u8| {
        (a as f32 + (b as f32 - a as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (lerp(r0, r1), lerp(g0, g1), lerp(b0, b1))
}

#[derive(Clone, Debug, PartialEq)]
pub enum TrayContent {
    Brand,
    Indicator {
        text: String,
        tooltip: String,
        /// Elapsed fraction (0..=1) drawn as the 2px bottom bar.
        time_progress: Option<f32>,
        /// Remaining percentage (0..=100) that tints the icon background.
        remaining_percent: Option<f32>,
    },
}

#[cfg(not(windows))]
use crate::model::AppEvent;

#[cfg(not(windows))]
pub struct TrayHandle;

#[cfg(not(windows))]
impl TrayHandle {
    pub fn shutdown(&mut self) {}
    pub fn set_content(&self, _content: TrayContent) {}
}

#[cfg(not(windows))]
pub fn spawn(_event_tx: async_channel::Sender<AppEvent>) -> Result<TrayHandle, String> {
    Err("当前构建仅支持 Windows 系统托盘".to_string())
}

#[cfg(windows)]
mod windows_tray {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{LazyLock, Mutex, OnceLock};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
        DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, IDC_ARROW,
        LoadCursorW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
        RegisterWindowMessageW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD,
        TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU,
        WM_DESTROY, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WNDCLASSEXW,
    };

    use crate::model::{AppEvent, TrayEvent};
    use crate::tray::{TrayContent, tray_tint};

    const TRAY_UID: u32 = 1;
    const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
    const WM_TRAY_UPDATE: u32 = WM_APP + 2;
    const MENU_OPEN: u32 = 1;
    const MENU_REFRESH: u32 = 2;
    const MENU_QUIT: u32 = 3;
    const DEFAULT_TOOLTIP: &str = "Prometheus Menubar\n双击打开设置";

    static TRAY_TX: OnceLock<async_channel::Sender<AppEvent>> = OnceLock::new();
    static TRAY_HICON: AtomicIsize = AtomicIsize::new(0);
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

    static PENDING_CONTENT: LazyLock<Mutex<Option<TrayContent>>> =
        LazyLock::new(|| Mutex::new(None));
    static CURRENT_TOOLTIP: LazyLock<Mutex<String>> =
        LazyLock::new(|| Mutex::new(DEFAULT_TOOLTIP.to_string()));
    static RENDERED_VISUAL: LazyLock<Mutex<Option<IconVisual>>> =
        LazyLock::new(|| Mutex::new(None));

    #[derive(Clone, Debug, PartialEq)]
    struct IconVisual {
        text: Option<String>,
        time_progress: Option<f32>,
        remaining_percent: Option<f32>,
    }

    impl IconVisual {
        fn brand() -> Self {
            Self {
                text: None,
                time_progress: None,
                remaining_percent: None,
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn fill_wide(buffer: &mut [u16], text: &str) {
        buffer.fill(0);
        let limit = buffer.len().saturating_sub(1);
        for (slot, unit) in buffer.iter_mut().take(limit).zip(text.encode_utf16()) {
            *slot = unit;
        }
    }

    fn send_event(event: TrayEvent) {
        if let Some(tx) = TRAY_TX.get() {
            let _ = tx.send_blocking(AppEvent::Tray(event));
        }
    }

    pub struct TrayHandle {
        hwnd: isize,
        thread: Option<JoinHandle<()>>,
    }

    impl TrayHandle {
        pub fn shutdown(&mut self) {
            if let Some(thread) = self.thread.take() {
                unsafe {
                    PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
                }
                let _ = thread.join();
            }
        }

        pub fn set_content(&self, content: TrayContent) {
            if let Ok(mut pending) = PENDING_CONTENT.lock() {
                *pending = Some(content);
            }
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_TRAY_UPDATE, 0, 0);
            }
        }
    }

    impl Drop for TrayHandle {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    pub fn spawn(event_tx: async_channel::Sender<AppEvent>) -> Result<TrayHandle, String> {
        if TRAY_TX.set(event_tx).is_err() {
            return Err("系统托盘已经初始化".to_string());
        }
        let (init_tx, init_rx) = mpsc::channel::<Result<isize, String>>();
        let thread = thread::Builder::new()
            .name("prometheus-tray".to_string())
            .spawn(move || tray_thread(init_tx))
            .map_err(|err| format!("无法启动托盘线程：{err}"))?;
        match init_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(hwnd)) => Ok(TrayHandle {
                hwnd,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => Err("等待托盘窗口初始化超时".to_string()),
        }
    }

    fn tray_thread(init_tx: Sender<Result<isize, String>>) {
        unsafe {
            let hinstance = GetModuleHandleW(ptr::null());
            let class_name = wide("PrometheusMenubarTrayWindow");
            let window_title = wide("Prometheus Menubar Tray");
            let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            TASKBAR_CREATED.store(taskbar_created, Ordering::Relaxed);

            let hicon = create_tray_icon();
            let cursor = LoadCursorW(ptr::null_mut(), IDC_ARROW);
            let window_class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: hicon,
                hCursor: cursor,
                hbrBackground: ptr::null_mut(),
                lpszMenuName: ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: hicon,
            };
            if RegisterClassExW(&window_class) == 0 {
                let _ = init_tx.send(Err("注册托盘窗口类失败".to_string()));
                return;
            }

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                window_title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            );
            if hwnd.is_null() {
                let _ = init_tx.send(Err("创建托盘消息窗口失败".to_string()));
                return;
            }

            if hicon.is_null() {
                let _ = init_tx.send(Err("创建托盘图标失败".to_string()));
                DestroyWindow(hwnd);
                return;
            }
            TRAY_HICON.store(hicon as isize, Ordering::Relaxed);
            add_tray_icon(hwnd, hicon, DEFAULT_TOOLTIP);

            let _ = init_tx.send(Ok(hwnd as isize));

            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }

            windows_sys::Win32::UI::WindowsAndMessaging::UnregisterClassW(
                class_name.as_ptr(),
                hinstance,
            );
        }
    }

    fn notify_icon_data(hwnd: HWND, hicon: *mut c_void, tooltip: &str) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: hicon,
            ..Default::default()
        };
        fill_wide(&mut data.szTip, tooltip);
        data
    }

    fn add_tray_icon(hwnd: HWND, hicon: *mut c_void, tooltip: &str) {
        let data = notify_icon_data(hwnd, hicon, tooltip);
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &data);
        }
    }

    fn delete_tray_icon(hwnd: HWND) {
        let hicon = TRAY_HICON.swap(0, Ordering::Relaxed) as *mut c_void;
        let tooltip = CURRENT_TOOLTIP
            .lock()
            .map(|value| value.clone())
            .unwrap_or_else(|_| DEFAULT_TOOLTIP.to_string());
        let data = notify_icon_data(hwnd, hicon, &tooltip);
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
            if !hicon.is_null() {
                DestroyIcon(hicon);
            }
        }
    }

    fn apply_tray_content(hwnd: HWND, content: TrayContent) {
        let (visual, tooltip) = match content {
            TrayContent::Brand => (IconVisual::brand(), DEFAULT_TOOLTIP.to_string()),
            TrayContent::Indicator {
                text,
                tooltip,
                time_progress,
                remaining_percent,
            } => (
                IconVisual {
                    text: Some(text),
                    time_progress,
                    remaining_percent,
                },
                tooltip,
            ),
        };
        let visual_changed = RENDERED_VISUAL
            .lock()
            .map(|slot| slot.as_ref() != Some(&visual))
            .unwrap_or(false);

        let old_icon = TRAY_HICON.load(Ordering::Relaxed) as *mut c_void;
        let hicon = if visual_changed {
            let new_icon = create_icon(&visual);
            if new_icon.is_null() {
                return;
            }
            new_icon
        } else {
            old_icon
        };
        if hicon.is_null() {
            return;
        }

        let data = notify_icon_data(hwnd, hicon, &tooltip);
        unsafe {
            if Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
                Shell_NotifyIconW(NIM_ADD, &data);
            }
        }
        if visual_changed {
            TRAY_HICON.store(hicon as isize, Ordering::Relaxed);
            if !old_icon.is_null() {
                unsafe {
                    DestroyIcon(old_icon);
                }
            }
            if let Ok(mut slot) = RENDERED_VISUAL.lock() {
                *slot = Some(visual);
            }
        }
        if let Ok(mut slot) = CURRENT_TOOLTIP.lock() {
            *slot = tooltip;
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let taskbar_created = TASKBAR_CREATED.load(Ordering::Relaxed);
        if taskbar_created != 0 && msg == taskbar_created {
            let hicon = TRAY_HICON.load(Ordering::Relaxed) as *mut c_void;
            if !hicon.is_null() {
                let tooltip = CURRENT_TOOLTIP
                    .lock()
                    .map(|value| value.clone())
                    .unwrap_or_else(|_| DEFAULT_TOOLTIP.to_string());
                add_tray_icon(hwnd, hicon, &tooltip);
            }
            return 0;
        }

        match msg {
            WM_TRAY_UPDATE => {
                let content = PENDING_CONTENT
                    .lock()
                    .ok()
                    .and_then(|mut pending| pending.take());
                if let Some(content) = content {
                    apply_tray_content(hwnd, content);
                }
                0
            }
            WM_TRAY_CALLBACK => {
                let mouse_message = (lparam as u32) & 0xFFFF;
                match mouse_message {
                    WM_LBUTTONDBLCLK => send_event(TrayEvent::OpenSettings),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_context_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_CLOSE => {
                unsafe {
                    DestroyWindow(hwnd);
                }
                0
            }
            WM_DESTROY => {
                delete_tray_icon(hwnd);
                unsafe {
                    PostQuitMessage(0);
                }
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn show_context_menu(hwnd: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let open = wide("打开设置");
            let refresh = wide("立即刷新");
            let quit = wide("退出");
            AppendMenuW(menu, MF_STRING, MENU_OPEN as usize, open.as_ptr());
            AppendMenuW(menu, MF_STRING, MENU_REFRESH as usize, refresh.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, quit.as_ptr());

            let mut point: POINT = std::mem::zeroed();
            GetCursorPos(&mut point);
            SetForegroundWindow(hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                point.x,
                point.y,
                0,
                hwnd,
                ptr::null(),
            );
            PostMessageW(hwnd, 0, 0, 0);
            DestroyMenu(menu);

            match selected as u32 {
                MENU_OPEN => send_event(TrayEvent::OpenSettings),
                MENU_REFRESH => send_event(TrayEvent::Refresh),
                MENU_QUIT => send_event(TrayEvent::Quit),
                _ => {}
            }
        }
    }

    // -----------------------------------------------------------------------
    // Programmatic icon creation (rounded tile, text, bottom time bar)
    // -----------------------------------------------------------------------

    fn in_rounded_rect(
        x: f32,
        y: f32,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        radius: f32,
    ) -> bool {
        if x < left || x > right || y < top || y > bottom {
            return false;
        }
        let inner_left = left + radius;
        let inner_right = right - radius;
        let inner_top = top + radius;
        let inner_bottom = bottom - radius;
        let cx = x.clamp(inner_left, inner_right);
        let cy = y.clamp(inner_top, inner_bottom);
        let dx = x - cx;
        let dy = y - cy;
        dx * dx + dy * dy <= radius * radius
    }

    fn inside_tile(x: f32, y: f32) -> bool {
        in_rounded_rect(x, y, 1.0, 1.0, 31.0, 31.0, 7.0)
    }

    fn inside_bars(x: f32, y: f32) -> bool {
        in_rounded_rect(x, y, 8.0, 14.0, 12.4, 25.0, 1.4)
            || in_rounded_rect(x, y, 13.8, 8.0, 18.2, 25.0, 1.4)
            || in_rounded_rect(x, y, 19.6, 17.0, 24.0, 25.0, 1.4)
    }

    fn blend(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
        let channel = |from: u8, to: u8| {
            (from as f32 + (to as f32 - from as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        (channel(a.0, b.0), channel(a.1, b.1), channel(a.2, b.2))
    }

    fn tile_gradient(remaining_percent: Option<f32>) -> ((u8, u8, u8), (u8, u8, u8)) {
        match remaining_percent {
            Some(pct) => {
                let base = tray_tint(pct);
                (
                    blend(base, (255, 255, 255), 0.10),
                    blend(base, (0, 0, 0), 0.12),
                )
            }
            None => ((0xF2, 0x6B, 0x3A), (0xD9, 0x48, 0x1F)),
        }
    }

    fn tile_color(x: f32, y: f32, gradient: ((u8, u8, u8), (u8, u8, u8))) -> (u8, u8, u8) {
        let t = ((x - 1.0) / 30.0 * 0.55 + (y - 1.0) / 30.0 * 0.45).clamp(0.0, 1.0);
        blend(gradient.0, gradient.1, t)
    }

    // 2px-tall elapsed-time bar along the bottom of the tile. The x range stays
    // inside the rounded bottom corners so every sample is fully covered.
    const BAR_TOP: f32 = 28.0;
    const BAR_BOTTOM: f32 = 30.0;
    const BAR_LEFT: f32 = 4.25;
    const BAR_RIGHT: f32 = 27.75;

    fn bar_color(x: f32, y: f32, progress: f32, tile: (u8, u8, u8)) -> (u8, u8, u8) {
        if y < BAR_TOP || y >= BAR_BOTTOM || x < BAR_LEFT || x >= BAR_RIGHT {
            return tile;
        }
        let progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_edge = BAR_LEFT + (BAR_RIGHT - BAR_LEFT) * progress;
        if x <= fill_edge {
            (255, 255, 255)
        } else {
            blend(tile, (255, 255, 255), 0.30)
        }
    }

    struct TextLayout {
        glyphs: Vec<[u8; 5]>,
        scale: f32,
        origin_x: f32,
        origin_y: f32,
    }

    fn glyph_rows(ch: char) -> Option<[u8; 5]> {
        let rows = match ch {
            '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
            '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
            '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
            '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
            '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
            '5' | 'S' => [0b111, 0b100, 0b111, 0b001, 0b111],
            '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
            '7' => [0b111, 0b001, 0b001, 0b001, 0b001],
            '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
            '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
            '%' => [0b101, 0b001, 0b010, 0b100, 0b101],
            '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
            '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
            'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
            'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
            'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
            'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
            'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
            'G' => [0b111, 0b100, 0b101, 0b101, 0b111],
            'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
            'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
            _ => return None,
        };
        Some(rows)
    }

    fn text_layout(text: &str) -> Option<TextLayout> {
        let glyphs: Vec<[u8; 5]> = text
            .chars()
            .map(|ch| ch.to_ascii_uppercase())
            .take(5)
            .map(glyph_rows)
            .collect::<Option<Vec<_>>>()?;
        if glyphs.is_empty() {
            return None;
        }
        let count = glyphs.len() as f32;
        let scale = (28.0 / (4.0 * count - 1.0)).min(3.4);
        let width = (4.0 * count - 1.0) * scale;
        let height = 5.0 * scale;
        Some(TextLayout {
            glyphs,
            scale,
            origin_x: (32.0 - width) / 2.0,
            origin_y: (32.0 - height) / 2.0,
        })
    }

    fn text_hit(layout: &TextLayout, x: f32, y: f32) -> bool {
        let gx = (x - layout.origin_x) / layout.scale;
        let gy = (y - layout.origin_y) / layout.scale;
        if gx < 0.0 || gy < 0.0 {
            return false;
        }
        let cell_x = gx.floor() as i32;
        let row = gy.floor() as i32;
        if !(0..5).contains(&row) {
            return false;
        }
        let glyph_index = (cell_x / 4) as usize;
        let column = cell_x % 4;
        if glyph_index >= layout.glyphs.len() || column >= 3 {
            return false;
        }
        let bits = layout.glyphs[glyph_index][row as usize];
        (bits >> (2 - column)) & 1 == 1
    }

    fn create_tray_icon() -> *mut c_void {
        create_icon(&IconVisual::brand())
    }

    fn create_icon(visual: &IconVisual) -> *mut c_void {
        const SIZE: usize = 32;
        const SAMPLES: usize = 4;
        let layout = visual.text.as_deref().and_then(text_layout);
        let gradient = tile_gradient(visual.remaining_percent);
        let mut xor = vec![0u8; SIZE * SIZE * 4];
        let mut and_mask = vec![0u8; SIZE * SIZE / 8];

        for y in 0..SIZE {
            for x in 0..SIZE {
                let mut r_sum = 0u32;
                let mut g_sum = 0u32;
                let mut b_sum = 0u32;
                let mut covered = 0u32;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        let fx = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                        let fy = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                        if !inside_tile(fx, fy) {
                            continue;
                        }
                        let tile = tile_color(fx, fy, gradient);
                        let (r, g, b) = if let Some(layout) = &layout {
                            if text_hit(layout, fx, fy) {
                                (255, 255, 255)
                            } else if let Some(progress) = visual.time_progress {
                                bar_color(fx, fy, progress, tile)
                            } else {
                                tile
                            }
                        } else if inside_bars(fx, fy) {
                            (255, 255, 255)
                        } else {
                            tile
                        };
                        r_sum += r as u32;
                        g_sum += g as u32;
                        b_sum += b as u32;
                        covered += 1;
                    }
                }
                if covered == 0 {
                    let byte_index = y * (SIZE / 8) + x / 8;
                    and_mask[byte_index] |= 0x80 >> (x % 8);
                    continue;
                }
                let offset = (y * SIZE + x) * 4;
                xor[offset] = (b_sum / covered) as u8;
                xor[offset + 1] = (g_sum / covered) as u8;
                xor[offset + 2] = (r_sum / covered) as u8;
                let alpha = (255.0 * covered as f32 / (SAMPLES * SAMPLES) as f32).round() as u8;
                xor[offset + 3] = alpha;
            }
        }

        unsafe {
            let hinstance = GetModuleHandleW(ptr::null());
            CreateIcon(
                hinstance,
                SIZE as i32,
                SIZE as i32,
                1,
                32,
                and_mask.as_ptr(),
                xor.as_ptr(),
            )
        }
    }
}

#[cfg(windows)]
pub use windows_tray::{TrayHandle, spawn};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_tint_runs_from_pink_at_full_remaining_to_green_at_zero() {
        assert_eq!(tray_tint(100.0), TRAY_FULL_REMAINING);
        assert_eq!(tray_tint(0.0), TRAY_EMPTY_REMAINING);
        assert_eq!(tray_tint(150.0), TRAY_FULL_REMAINING);
        assert_eq!(tray_tint(-10.0), TRAY_EMPTY_REMAINING);
        assert_eq!(tray_tint(f32::NAN), TRAY_EMPTY_REMAINING);

        let mid = tray_tint(50.0);
        assert!(mid.0 > TRAY_EMPTY_REMAINING.0 && mid.0 < TRAY_FULL_REMAINING.0);
        assert!(mid.2 > TRAY_EMPTY_REMAINING.2 && mid.2 < TRAY_FULL_REMAINING.2);
        assert!(TRAY_FULL_REMAINING.0 > TRAY_FULL_REMAINING.1);
        assert!(TRAY_FULL_REMAINING.2 > TRAY_FULL_REMAINING.1);
        assert!(TRAY_EMPTY_REMAINING.1 > TRAY_EMPTY_REMAINING.0);
    }
}
