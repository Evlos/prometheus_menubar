#[cfg(not(windows))]
use crate::model::AppEvent;

#[cfg(not(windows))]
pub struct TrayHandle;

#[cfg(not(windows))]
impl TrayHandle {
    pub fn shutdown(&mut self) {}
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
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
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

    const TRAY_UID: u32 = 1;
    const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
    const MENU_OPEN: u32 = 1;
    const MENU_REFRESH: u32 = 2;
    const MENU_QUIT: u32 = 3;

    static TRAY_TX: OnceLock<async_channel::Sender<AppEvent>> = OnceLock::new();
    static TRAY_HICON: AtomicIsize = AtomicIsize::new(0);
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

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
            add_tray_icon(hwnd, hicon);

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

    fn notify_icon_data(hwnd: HWND, hicon: *mut c_void) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: hicon,
            ..Default::default()
        };
        fill_wide(&mut data.szTip, "Prometheus Menubar\n双击打开设置");
        data
    }

    fn add_tray_icon(hwnd: HWND, hicon: *mut c_void) {
        let data = notify_icon_data(hwnd, hicon);
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &data);
        }
    }

    fn delete_tray_icon(hwnd: HWND) {
        let hicon = TRAY_HICON.swap(0, Ordering::Relaxed) as *mut c_void;
        let data = notify_icon_data(hwnd, hicon);
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
            if !hicon.is_null() {
                DestroyIcon(hicon);
            }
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
                add_tray_icon(hwnd, hicon);
            }
            return 0;
        }

        match msg {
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
    // Programmatic icon creation (rounded orange tile + white metric bars)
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

    fn tile_color(x: f32, y: f32) -> (u8, u8, u8) {
        let t = ((x - 1.0) / 30.0 * 0.55 + (y - 1.0) / 30.0 * 0.45).clamp(0.0, 1.0);
        let top = (0xF2u8, 0x6Bu8, 0x3Au8);
        let bottom = (0xD9u8, 0x48u8, 0x1Fu8);
        (
            (top.0 as f32 + (bottom.0 as f32 - top.0 as f32) * t) as u8,
            (top.1 as f32 + (bottom.1 as f32 - top.1 as f32) * t) as u8,
            (top.2 as f32 + (bottom.2 as f32 - top.2 as f32) * t) as u8,
        )
    }

    fn create_tray_icon() -> *mut c_void {
        const SIZE: usize = 32;
        const SAMPLES: usize = 4;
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
                        let (r, g, b) = if inside_bars(fx, fy) {
                            (255, 255, 255)
                        } else {
                            tile_color(fx, fy)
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
