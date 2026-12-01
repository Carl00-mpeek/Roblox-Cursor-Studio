//! C# `TrayIcon` karşılığı ("Kapatınca tepsiye küçült"): tepsi simgesi yalnızca özellik açıkken vardır.
//!
//! Simge kendi iş parçacığındaki gizli bir pencereye bağlıdır (Shell_NotifyIcon). Sol tık ve
//! çift tık "göster", sağ tık "Aç / Çık" menüsünü açar. Explorer yeniden başlarsa simge
//! (TaskbarCreated mesajıyla) yeniden eklenir. Geri çağrılar tepsi iş parçacığından gelir.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, Once};
use std::thread::JoinHandle;

use rbxcs_core::config::LOGO_ICO;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW, LoadIconW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenu,
    TranslateMessage, GWLP_USERDATA, HICON, IDI_APPLICATION, LR_DEFAULTCOLOR, MF_SEPARATOR, MF_STRING, MSG,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSEXW,
};

use crate::win32::wide;

pub type Callback = Arc<dyn Fn() + Send + Sync>;

const WM_TRAY: u32 = WM_APP + 10;
const WM_REFRESH: u32 = WM_APP + 11;
const CLASS_NAME: &str = "RBXCursorStudioTray";
const CMD_OPEN: usize = 1;
const CMD_QUIT: usize = 2;

#[derive(Clone)]
struct Labels {
    open: String,
    quit: String,
    tooltip: String,
}

struct Shared {
    show: Callback,
    quit: Callback,
    labels: Mutex<Labels>,
}

struct Running {
    hwnd: usize,
    thread: Option<JoinHandle<()>>,
}

pub struct TrayIcon {
    shared: Arc<Shared>,
    running: Mutex<Option<Running>>,
}

fn trim(s: &str) -> String {
    let u: Vec<u16> = s.encode_utf16().take(60).collect();
    String::from_utf16_lossy(&u)
}

impl TrayIcon {
    pub fn new(show: Callback, quit: Callback) -> Self {
        TrayIcon {
            shared: Arc::new(Shared {
                show,
                quit,
                labels: Mutex::new(Labels {
                    open: "Open RBX Cursor Studio".into(),
                    quit: "Quit".into(),
                    tooltip: "RBX Cursor Studio".into(),
                }),
            }),
            running: Mutex::new(None),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.running.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Simgeyi açar/kapatır; `None` verilen etiketler değişmez.
    pub fn configure(&self, enabled: bool, open: Option<&str>, quit: Option<&str>, tooltip: Option<&str>) {
        {
            let mut l = self.shared.labels.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(v) = open {
                l.open = trim(v);
            }
            if let Some(v) = quit {
                l.quit = trim(v);
            }
            if let Some(v) = tooltip {
                l.tooltip = trim(v);
            }
        }
        if !enabled {
            self.destroy();
            return;
        }
        let mut r = self.running.lock().unwrap_or_else(|e| e.into_inner());
        match r.as_ref() {
            Some(run) => unsafe {
                PostMessageW(run.hwnd as HWND, WM_REFRESH, 0, 0);
            },
            None => *r = spawn(self.shared.clone()),
        }
    }

    fn destroy(&self) {
        let Some(mut run) = self.running.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        unsafe {
            PostMessageW(run.hwnd as HWND, WM_CLOSE, 0, 0);
        }
        if let Some(t) = run.thread.take() {
            // "Çık" menüsünden çağrıldıysa kendi iş parçacığımızı bekleyemeyiz.
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn spawn(shared: Arc<Shared>) -> Option<Running> {
    let (tx, rx) = channel::<usize>();
    let thread = std::thread::Builder::new()
        .name("TrayIcon".into())
        .spawn(move || unsafe {
            static REGISTER: Once = Once::new();
            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide(CLASS_NAME);
            REGISTER.call_once(|| {
                let mut wc: WNDCLASSEXW = std::mem::zeroed();
                wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
                wc.lpfnWndProc = Some(wnd_proc);
                wc.hInstance = inst;
                wc.lpszClassName = class.as_ptr();
                RegisterClassExW(&wc);
            });
            // Üst düzey ama hiç gösterilmeyen pencere: TaskbarCreated yayınını yalnızca bunlar alır.
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                inst,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                let _ = tx.send(0);
                return;
            }
            let state = Box::new(WindowState { shared, icon: load_icon(), taskbar_created: taskbar_created_msg() });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            notify(hwnd, NIM_ADD);
            let _ = tx.send(hwnd as usize);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok()?;
    match rx.recv() {
        Ok(h) if h != 0 => Some(Running { hwnd: h, thread: Some(thread) }),
        _ => None,
    }
}

struct WindowState {
    shared: Arc<Shared>,
    icon: HICON,
    taskbar_created: u32,
}

fn taskbar_created_msg() -> u32 {
    let name = wide("TaskbarCreated");
    unsafe { RegisterWindowMessageW(name.as_ptr()) }
}

unsafe fn state<'a>(hwnd: HWND) -> Option<&'a WindowState> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState).as_ref()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

unsafe fn notify(hwnd: HWND, op: u32) {
    let Some(st) = state(hwnd) else { return };
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    if op != NIM_DELETE {
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = st.icon;
        let tip = st.shared.labels.lock().unwrap_or_else(|e| e.into_inner()).tooltip.clone();
        copy_wide(&mut nid.szTip, &tip);
    }
    Shell_NotifyIconW(op, &nid);
}

unsafe fn show_menu(hwnd: HWND, st: &WindowState) {
    let labels = st.shared.labels.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let (open, quit) = (wide(&labels.open), wide(&labels.quit));
    AppendMenuW(menu, MF_STRING, CMD_OPEN, open.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(menu, MF_STRING, CMD_QUIT, quit.as_ptr());
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    // Menü, dışına tıklanınca kapanabilsin diye pencere öne alınır (bilinen Shell gereksinimi).
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    ) as usize;
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    match cmd {
        CMD_OPEN => (st.shared.show)(),
        CMD_QUIT => (st.shared.quit)(),
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            if let Some(st) = state(hwnd) {
                match lparam as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => (st.shared.show)(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, st),
                    _ => {}
                }
            }
            0
        }
        WM_REFRESH => {
            notify(hwnd, NIM_MODIFY);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            notify(hwnd, NIM_DELETE);
            let p = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut WindowState;
            if !p.is_null() {
                let st = Box::from_raw(p);
                if !st.icon.is_null() {
                    DestroyIcon(st.icon);
                }
            }
            PostQuitMessage(0);
            0
        }
        _ => {
            if let Some(st) = state(hwnd) {
                if st.taskbar_created != 0 && msg == st.taskbar_created {
                    notify(hwnd, NIM_ADD);
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

/// Gömülü logo.ico içinden 16×16'ya en yakın görüntüyü seçip simge oluşturur.
fn load_icon() -> HICON {
    if let Some((off, len)) = pick_ico_entry(LOGO_ICO, 16) {
        let data = &LOGO_ICO[off..off + len];
        let h = unsafe { CreateIconFromResourceEx(data.as_ptr(), data.len() as u32, 1, 0x0003_0000, 16, 16, LR_DEFAULTCOLOR) };
        if !h.is_null() {
            return h;
        }
    }
    // Paylaşılan sistem simgesi; DestroyIcon'a verilmesi zararsızdır.
    unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) }
}

/// ICO dizininden istenen boyuta en yakın girdinin (ofset, uzunluk) bilgisi.
pub fn pick_ico_entry(ico: &[u8], want: u32) -> Option<(usize, usize)> {
    if ico.len() < 6 || ico[0] != 0 || ico[1] != 0 || ico[2] != 1 || ico[3] != 0 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut best: Option<(u32, u16, usize, usize)> = None;
    for i in 0..count {
        let e = 6 + i * 16;
        if e + 16 > ico.len() {
            break;
        }
        let w = if ico[e] == 0 { 256 } else { ico[e] as u32 };
        let bpp = u16::from_le_bytes([ico[e + 6], ico[e + 7]]);
        let len = u32::from_le_bytes([ico[e + 8], ico[e + 9], ico[e + 10], ico[e + 11]]) as usize;
        let off = u32::from_le_bytes([ico[e + 12], ico[e + 13], ico[e + 14], ico[e + 15]]) as usize;
        if off.checked_add(len).is_none_or(|end| end > ico.len()) {
            continue;
        }
        let dist = w.abs_diff(want);
        let better = match best {
            None => true,
            Some((bd, bb, _, _)) => dist < bd || (dist == bd && bpp > bb),
        };
        if better {
            best = Some((dist, bpp, off, len));
        }
    }
    best.map(|(_, _, off, len)| (off, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_logo_has_usable_icon() {
        let (off, len) = pick_ico_entry(LOGO_ICO, 16).expect("logo.ico girdisi");
        assert!(len > 0 && off + len <= LOGO_ICO.len());
        let h = load_icon();
        assert!(!h.is_null());
        assert!(pick_ico_entry(b"not an icon", 16).is_none());
    }

    #[test]
    fn labels_are_trimmed_to_60() {
        assert_eq!(trim(&"ş".repeat(80)).chars().count(), 60);
    }
}
