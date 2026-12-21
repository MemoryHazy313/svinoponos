//! Минимум WinAPI: активное окно игры и его клиентская область, захват областей экрана, глобальные
//! горячие клавиши, приоритеты потоков. Только чтение информации об окнах и пикселей экрана:
//! никаких ReadProcessMemory, инъекций и перехватчиков ввода. Вне Windows всё возвращает «окна нет».

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use crate::config::Region;
use crate::frame::Frame;
use crate::hotkeys::{self, combo_active};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameWindow {
    pub hwnd: isize,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::HiDpi::{PROCESS_PER_MONITOR_DPI_AWARE, SetProcessDpiAwareness};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn process_name(pid: u32) -> String {
        unsafe {
            // только имя процесса, без доступа к его памяти
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 1024];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(h);
            if ok == 0 {
                return String::new();
            }
            let full = String::from_utf16_lossy(&buf[..size as usize]);
            let name = full.rsplit('\\').next().unwrap_or("").to_string();
            name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(&name).to_string()
        }
    }

    /// Имя процесса последнего окна переднего плана: окно игры проверяется ~40 раз в секунду
    /// (потоки позиции и наград, горячие клавиши), а открывать процесс каждый раз незачем.
    static LAST_PROCESS: std::sync::Mutex<Option<(isize, u32, String)>> = std::sync::Mutex::new(None);

    fn is_process(hwnd: isize, pid: u32, process: &str) -> bool {
        let mut last = LAST_PROCESS.lock().unwrap();
        if let Some((h, p, name)) = last.as_ref() {
            if *h == hwnd && *p == pid {
                return name.eq_ignore_ascii_case(process);
            }
        }
        let name = process_name(pid);
        let ok = name.eq_ignore_ascii_case(process);
        // пустое имя (процесс не открылся) не запоминаем — спросим ещё раз
        *last = (!name.is_empty()).then_some((hwnd, pid, name));
        ok
    }

    pub fn foreground_game_window(process: &str) -> Option<GameWindow> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if !is_process(hwnd as isize, pid, process) {
                return None;
            }
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetClientRect(hwnd, &mut r) == 0 {
                return None;
            }
            let mut pt = POINT { x: 0, y: 0 };
            ClientToScreen(hwnd, &mut pt);
            let (w, h) = ((r.right - r.left) as i64, (r.bottom - r.top) as i64);
            if h < 400 || w < 600 {
                return None; // свёрнуто или служебное окно
            }
            Some(GameWindow { hwnd: hwnd as isize, x: pt.x as i64, y: pt.y as i64, w, h })
        }
    }

    pub fn set_dpi_awareness() {
        unsafe {
            if SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE) != 0 {
                windows_sys::Win32::UI::WindowsAndMessaging::SetProcessDPIAware();
            }
        }
    }

    pub fn lower_process_priority() {
        unsafe {
            SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
        }
    }

    pub fn lower_thread_priority(level: i32) {
        unsafe {
            SetThreadPriority(GetCurrentThread(), level);
        }
    }

    pub fn exclude_from_capture(hwnd: isize) -> bool {
        unsafe { SetWindowDisplayAffinity(hwnd as HWND, windows_sys::Win32::UI::WindowsAndMessaging::WDA_EXCLUDEFROMCAPTURE) != 0 }
    }

    /// Окно этого же процесса по заголовку (у оверлеев заголовок уникальный).
    pub fn own_window_by_title(title: &str) -> Option<isize> {
        let w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let h = FindWindowW(std::ptr::null(), w.as_ptr());
            if h.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            (pid == GetCurrentProcessId()).then_some(h as isize)
        }
    }

    /// Окно-наложение: не берёт фокус, не видно на панели задач, мышь проходит насквозь,
    /// и само не попадает в захват экрана (Windows 10 2004+), чтобы программа не читала свой рисунок.
    /// исходные обработчики окон-наложений (своих окон программы), см. `overlay_proc`
    static OVERLAY_PROCS: std::sync::Mutex<Vec<(isize, isize)>> = std::sync::Mutex::new(Vec::new());

    /// Обработчик окна-наложения поверх обработчика winit. winit у окон без рамки нарочно оставляет
    /// сверху 1 px неклиентской области (под тень) — над стрелкой и мини-картой это была полоска.
    /// Здесь клиентская область — всё окно; остальное уходит исходному обработчику.
    unsafe extern "system" fn overlay_proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
        if msg == WM_NCCALCSIZE && w != 0 {
            return 0;
        }
        let orig = OVERLAY_PROCS.lock().ok().and_then(|v| v.iter().find(|e| e.0 == h as isize).map(|e| e.1));
        match orig {
            Some(p) => unsafe {
                let f: WNDPROC = std::mem::transmute::<isize, WNDPROC>(p);
                CallWindowProcW(f, h, msg, w, l)
            },
            None => unsafe { DefWindowProcW(h, msg, w, l) },
        }
    }

    pub fn make_overlay(hwnd: isize) -> bool {
        unsafe {
            let h = hwnd as HWND;
            if let Ok(mut v) = OVERLAY_PROCS.lock() {
                if !v.iter().any(|e| e.0 == hwnd) {
                    let old = SetWindowLongPtrW(h, GWLP_WNDPROC, (overlay_proc as unsafe extern "system" fn(HWND, u32, usize, isize) -> isize) as usize as isize);
                    if old != 0 {
                        v.push((hwnd, old));
                    }
                }
            }
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let want = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST) as isize;
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | want) & !(WS_EX_APPWINDOW as isize));
            // Windows 11 рисует у окон без рамки тонкую обводку, тень и скругление — у прозрачного окна это
            // и был видимый «квадрат над мини-картой» и «прямоугольник над стрелкой». Всё это выключаем.
            use windows_sys::Win32::Graphics::Dwm::*;
            let none: u32 = DWMWA_COLOR_NONE;
            DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, &none as *const u32 as *const _, 4);
            let corner: i32 = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &corner as *const i32 as *const _, 4);
            let nc: i32 = DWMNCRP_DISABLED;
            DwmSetWindowAttribute(h, DWMWA_NCRENDERING_POLICY as u32, &nc as *const i32 as *const _, 4);
            let backdrop: i32 = 1; // DWMSBT_NONE
            DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE as u32, &backdrop as *const i32 as *const _, 4);
            // у окна не должно остаться ни одного стиля рамки: иначе Windows рисует по верхнему краю
            // тонкую тёмную полосу (остаток рамки изменения размера/заголовка)
            let st = GetWindowLongPtrW(h, GWL_STYLE);
            let frame = (WS_CAPTION | WS_THICKFRAME | WS_BORDER | WS_DLGFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize;
            SetWindowLongPtrW(h, GWL_STYLE, (st & !frame) | WS_POPUP as isize);
            let m = windows_sys::Win32::UI::Controls::MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 0 };
            DwmExtendFrameIntoClientArea(h, &m);
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) != 0
        }
    }

    /// Показать или спрятать окно, не трогая фокус (закрывать окна-наложения нельзя — см. overlay.rs).
    pub fn show_no_activate(hwnd: isize, show: bool) {
        let flag = if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        unsafe {
            SetWindowPos(hwnd as HWND, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | flag);
        }
    }

    pub fn keep_topmost(hwnd: isize) {
        unsafe {
            SetWindowPos(hwnd as HWND, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    pub fn key_down(vk: u32) -> bool {
        unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }

    /// Захват прямоугольника экрана через GDI (как mss в Python-версии). Буферы переиспользуются.
    pub struct Grabber {
        screen: HDC,
        mem: HDC,
        bmp: HBITMAP,
        size: (i32, i32),
        buf: Vec<u8>,
    }

    unsafe impl Send for Grabber {}

    impl Grabber {
        pub fn new() -> Grabber {
            unsafe {
                let screen = GetDC(std::ptr::null_mut());
                Grabber { screen, mem: CreateCompatibleDC(screen), bmp: std::ptr::null_mut(), size: (0, 0), buf: Vec::new() }
            }
        }

        pub fn grab_rect(&mut self, x: i32, y: i32, w: i32, h: i32) -> Option<Frame> {
            if w <= 0 || h <= 0 {
                return None;
            }
            unsafe {
                if self.size != (w, h) {
                    if !self.bmp.is_null() {
                        DeleteObject(self.bmp);
                    }
                    self.bmp = CreateCompatibleBitmap(self.screen, w, h);
                    SelectObject(self.mem, self.bmp);
                    self.size = (w, h);
                    self.buf = vec![0u8; (w * h * 4) as usize];
                }
                if BitBlt(self.mem, 0, 0, w, h, self.screen, x, y, SRCCOPY | CAPTUREBLT) == 0 {
                    return None;
                }
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = w;
                bi.bmiHeader.biHeight = -h; // сверху вниз
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                bi.bmiHeader.biCompression = BI_RGB;
                let n = GetDIBits(self.mem, self.bmp, 0, h as u32, self.buf.as_mut_ptr().cast(), &mut bi, DIB_RGB_COLORS);
                if n == 0 {
                    return None;
                }
            }
            Some(Frame::from_bgra(w as usize, h as usize, &self.buf))
        }
    }

    impl Drop for Grabber {
        fn drop(&mut self) {
            unsafe {
                if !self.bmp.is_null() {
                    DeleteObject(self.bmp);
                }
                DeleteDC(self.mem);
                ReleaseDC(std::ptr::null_mut(), self.screen);
            }
        }
    }

    pub fn thread_id() -> u32 {
        unsafe { GetCurrentThreadId() }
    }

    pub fn register(id: i32, mods: u32, vk: u32) -> bool {
        unsafe { RegisterHotKey(std::ptr::null_mut(), id, mods, vk) != 0 }
    }

    pub fn unregister(id: i32) {
        unsafe {
            UnregisterHotKey(std::ptr::null_mut(), id);
        }
    }

    /// Ждёт WM_HOTKEY в очереди текущего потока; false — пришёл WM_QUIT.
    pub fn wait_hotkey() -> Option<Option<i32>> {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                return None;
            }
            Some((msg.message == WM_HOTKEY).then_some(msg.wParam as i32))
        }
    }

    pub fn post_quit(tid: u32) {
        unsafe {
            PostThreadMessageW(tid, WM_QUIT, 0, 0);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn foreground_game_window(_p: &str) -> Option<GameWindow> {
        None
    }
    pub fn set_dpi_awareness() {}
    pub fn lower_process_priority() {}
    pub fn lower_thread_priority(_l: i32) {}
    pub fn exclude_from_capture(_h: isize) -> bool {
        false
    }
    pub fn keep_topmost(_h: isize) {}
    pub fn own_window_by_title(_t: &str) -> Option<isize> {
        None
    }
    pub fn make_overlay(_h: isize) -> bool {
        false
    }
    pub fn show_no_activate(_h: isize, _show: bool) {}
    pub fn key_down(_vk: u32) -> bool {
        false
    }
    pub struct Grabber;
    impl Grabber {
        pub fn new() -> Grabber {
            Grabber
        }
        pub fn grab_rect(&mut self, _x: i32, _y: i32, _w: i32, _h: i32) -> Option<Frame> {
            None
        }
    }
    pub fn thread_id() -> u32 {
        0
    }
    pub fn register(_id: i32, _m: u32, _vk: u32) -> bool {
        false
    }
    pub fn unregister(_id: i32) {}
    pub fn wait_hotkey() -> Option<Option<i32>> {
        None
    }
    pub fn post_quit(_tid: u32) {}
}

pub use imp::{Grabber, exclude_from_capture, foreground_game_window, keep_topmost, key_down, make_overlay, show_no_activate, own_window_by_title, lower_process_priority,
              lower_thread_priority, set_dpi_awareness};

impl Grabber {
    /// Область эталона 1920×1080, пересчитанная под окно игры.
    pub fn grab(&mut self, region: &Region, win: &GameWindow) -> Option<Frame> {
        let (x, y, w, h) = region.scaled(win.x, win.y, win.w, win.h);
        self.grab_rect(x as i32, y as i32, w as i32, h as i32)
    }
}

impl Default for Grabber {
    fn default() -> Self {
        Grabber::new()
    }
}

/// Свободно ли сочетание в системе: занимаем и тут же отпускаем.
pub fn probe_hotkey(text: &str) -> bool {
    let Ok((mods, vk)) = hotkeys::parse_hotkey(text) else { return false };
    if hotkeys::has_mouse(text) {
        return cfg!(windows);
    }
    if imp::register(0xBFFF, mods, vk) {
        imp::unregister(0xBFFF);
        true
    } else {
        false
    }
}

/// Глобальные горячие клавиши в своём потоке. Клавиши — RegisterHotKey; кнопки мыши и клавиши, занятые
/// другой программой, — опрос GetAsyncKeyState каждые 12 мс (без перехватчиков, клик доходит до игры).
pub struct HotkeyListener {
    pub failed: Vec<String>,
    pub polled: Vec<i32>,
    stop: Arc<AtomicBool>,
    tid: u32,
    threads: Vec<JoinHandle<()>>,
}

impl HotkeyListener {
    pub fn start(hotkeys: Vec<(i32, String)>, callback: impl Fn(i32) + Send + Sync + 'static) -> HotkeyListener {
        let callback = Arc::new(callback);
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let cb = callback.clone();
        let keys = hotkeys.clone();
        let msg_thread = std::thread::Builder::new()
            .name("hotkeys".into())
            .spawn(move || {
                let mut registered = Vec::new();
                let mut polled = Vec::new();
                let mut failed = Vec::new();
                for (id, text) in &keys {
                    match hotkeys::parse_hotkey(text) {
                        Err(_) => failed.push(text.clone()),
                        Ok((mods, vk)) if hotkeys::has_mouse(text) => polled.push((*id, mods, vk)),
                        Ok((mods, vk)) => {
                            if imp::register(*id, mods, vk) {
                                registered.push(*id);
                            } else {
                                polled.push((*id, mods, vk)); // занято другой программой
                            }
                        }
                    }
                }
                let _ = tx.send((imp::thread_id(), polled, failed));
                while let Some(msg) = imp::wait_hotkey() {
                    if let Some(id) = msg {
                        cb(id);
                    }
                }
                for id in registered {
                    imp::unregister(id);
                }
            })
            .expect("поток горячих клавиш");
        let (tid, polled, failed) = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or((0, vec![], vec![]));
        let mut threads = vec![msg_thread];
        let polled_ids = polled.iter().map(|p| p.0).collect();
        if !polled.is_empty() {
            let stop2 = stop.clone();
            threads.push(
                std::thread::Builder::new()
                    .name("hotkeys-poll".into())
                    .spawn(move || {
                        let mut was = vec![false; polled.len()];
                        while !stop2.load(Ordering::Relaxed) {
                            std::thread::sleep(std::time::Duration::from_millis(12));
                            for (i, (id, mods, vk)) in polled.iter().enumerate() {
                                let now = combo_active(*mods, *vk, imp::key_down);
                                if now && !was[i] {
                                    callback(*id);
                                }
                                was[i] = now;
                            }
                        }
                    })
                    .expect("поток опроса клавиш"),
            );
        }
        HotkeyListener { failed, polled: polled_ids, stop, tid, threads }
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if self.tid != 0 {
            imp::post_quit(self.tid);
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for HotkeyListener {
    fn drop(&mut self) {
        self.stop();
    }
}
