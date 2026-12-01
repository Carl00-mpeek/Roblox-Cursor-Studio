//! C# `Services/Hotkeys.cs` karşılığı: işletim sistemi seviyesinde global kısayollar
//! (`RegisterHotKey`). Roblox odaktayken de çalışır. Kısayollar Electron'un "accelerator"
//! biçiminde saklanır ("Control+Alt+1"), böylece eski config.json değerleri aynen kullanılabilir.
//!
//! Kısayollar, onları kaydeden pencerenin iş parçacığına bağlıdır. Bu yüzden yönetici kendi
//! iş parçacığında yalnızca mesaj alan görünmez bir pencere (HWND_MESSAGE) çalıştırır; kayıt
//! istekleri ona `SendMessage` ile iletilir. İşleyiciler bu iş parçacığından çağrılır.

use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, Once};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, RegisterHotKey, UnregisterHotKey, VkKeyScanW, MAPVK_VK_TO_CHAR, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowLongPtrW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SendMessageW, SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA, HWND_MESSAGE,
    MSG, WM_APP, WM_CLOSE, WM_DESTROY, WM_HOTKEY, WNDCLASSEXW,
};

use crate::win32::wide;

pub type Handler = Arc<dyn Fn() + Send + Sync>;

const WM_REGISTER: u32 = WM_APP + 1;
const WM_UNREGISTER: u32 = WM_APP + 2;
const CLASS_NAME: &str = "RBXCursorStudioHotkeys";

#[derive(Default)]
struct Inner {
    handlers: HashMap<i32, Handler>,
    by_accelerator: HashMap<String, i32>,
    next_id: i32,
}

pub struct HotkeyManager {
    hwnd: usize,
    inner: Arc<Mutex<Inner>>,
    thread: Option<JoinHandle<()>>,
}

impl HotkeyManager {
    pub fn new() -> Self {
        let inner = Arc::new(Mutex::new(Inner { next_id: 1, ..Default::default() }));
        let (tx, rx) = channel::<usize>();
        let thread_inner = inner.clone();
        let thread = std::thread::Builder::new()
            .name("Hotkeys".into())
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
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    inst,
                    std::ptr::null_mut(),
                );
                if hwnd.is_null() {
                    let _ = tx.send(0);
                    return;
                }
                // Pencere yaşadıkça geçerli kalan paylaşılan durum (WM_DESTROY'da bırakılır).
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Arc::into_raw(thread_inner) as isize);
                let _ = tx.send(hwnd as usize);
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok();
        let hwnd = rx.recv().unwrap_or(0);
        HotkeyManager { hwnd, inner, thread }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Kısayolu kaydeder; geçersizse ya da başka bir uygulama kullanıyorsa false.
    pub fn register(&self, accelerator: &str, handler: Handler) -> bool {
        let Some((mods, vk)) = try_parse(accelerator) else { return false };
        if self.hwnd == 0 {
            return false;
        }
        let id = {
            let mut g = self.lock();
            let id = g.next_id;
            g.next_id += 1;
            id
        };
        let packed = ((vk as isize) << 16) | (mods | MOD_NOREPEAT) as isize;
        let ok = unsafe { SendMessageW(self.hwnd as HWND, WM_REGISTER, id as WPARAM, packed) } != 0;
        if !ok {
            return false;
        }
        let mut g = self.lock();
        g.handlers.insert(id, handler);
        g.by_accelerator.insert(normalize(accelerator), id);
        true
    }

    pub fn is_registered(&self, accelerator: &str) -> bool {
        self.lock().by_accelerator.contains_key(&normalize(accelerator))
    }

    pub fn unregister_all(&self) {
        let ids: Vec<i32> = {
            let mut g = self.lock();
            g.by_accelerator.clear();
            g.handlers.drain().map(|(id, _)| id).collect()
        };
        if self.hwnd == 0 {
            return;
        }
        for id in ids {
            unsafe {
                SendMessageW(self.hwnd as HWND, WM_UNREGISTER, id as WPARAM, 0);
            }
        }
    }
}

impl Default for HotkeyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.unregister_all();
        if self.hwnd != 0 {
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
        if let Some(t) = self.thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_REGISTER => {
            let (mods, vk) = ((lparam & 0xFFFF) as u32, ((lparam >> 16) & 0xFFFF) as u32);
            RegisterHotKey(hwnd, wparam as i32, mods, vk) as LRESULT
        }
        WM_UNREGISTER => UnregisterHotKey(hwnd, wparam as i32) as LRESULT,
        WM_HOTKEY => {
            let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Mutex<Inner>;
            if !p.is_null() {
                let h = (*p).lock().unwrap_or_else(|e| e.into_inner()).handlers.get(&(wparam as i32)).cloned();
                if let Some(h) = h {
                    h();
                }
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            let p = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *const Mutex<Inner>;
            if !p.is_null() {
                drop(Arc::from_raw(p));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn normalize(acc: &str) -> String {
    acc.replace(' ', "").to_lowercase()
}

/// Accelerator metnini (değiştiriciler, sanal tuş kodu) çiftine çevirir.
pub fn try_parse(accelerator: &str) -> Option<(u32, u32)> {
    if accelerator.trim().is_empty() {
        return None;
    }
    let parts: Vec<&str> = accelerator.split('+').collect();
    let mut mods = 0u32;
    let mut key: Option<&str> = None;
    for (i, raw) in parts.iter().enumerate() {
        let t = raw.trim();
        // "Control++" gibi artı tuşu: boş parça
        if t.is_empty() {
            if i == parts.len() - 1 {
                key = Some("+");
            }
            continue;
        }
        match t.to_lowercase().as_str() {
            "control" | "ctrl" | "commandorcontrol" | "cmdorctrl" | "command" | "cmd" => mods |= MOD_CONTROL,
            "alt" | "option" | "altgr" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "super" | "meta" | "win" => mods |= MOD_WIN,
            _ => key = Some(t),
        }
    }
    let vk = key_to_vk(key?);
    (vk != 0).then_some((mods, vk))
}

fn key_to_vk(key: &str) -> u32 {
    let k = key.to_lowercase();
    if k.len() > 1 && k.starts_with('f') {
        if let Ok(n) = k[1..].parse::<u32>() {
            if (1..=24).contains(&n) {
                return 0x70 + n - 1;
            }
        }
    }
    let kb = k.as_bytes();
    if k.starts_with("num") && kb.len() == 4 && kb[3].is_ascii_digit() {
        return 0x60 + (kb[3] - b'0') as u32;
    }
    match k.as_str() {
        "space" => return 0x20,
        "esc" | "escape" => return 0x1B,
        "up" => return 0x26,
        "down" => return 0x28,
        "left" => return 0x25,
        "right" => return 0x27,
        "enter" | "return" => return 0x0D,
        "backspace" => return 0x08,
        "delete" => return 0x2E,
        "insert" => return 0x2D,
        "home" => return 0x24,
        "end" => return 0x23,
        "pageup" => return 0x21,
        "pagedown" => return 0x22,
        "tab" => return 0x09,
        "plus" => return 0xBB,
        _ => {}
    }
    let units: Vec<u16> = key.encode_utf16().collect();
    if units.len() == 1 {
        let c = char::from_u32(units[0] as u32).map(|c| c.to_ascii_uppercase()).unwrap_or('\0');
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return c as u32;
        }
        let r = unsafe { VkKeyScanW(units[0]) };
        if r != -1 {
            return (r & 0xFF) as u32;
        }
    }
    0
}

/// Sanal tuş kodunu ve basılı değiştiricileri accelerator metnine çevirir (C# `FromKeyEvent`).
/// Değiştirici tuşsuz kısayollar reddedilir (`allow_bare_function_key` ile tek başına F1–F24 kabul edilir).
pub fn from_key_event(vk: u32, ctrl: bool, alt: bool, shift: bool, win: bool, allow_bare_function_key: bool) -> Option<String> {
    // değiştirici tuşların kendisi (Shift/Ctrl/Alt ve sol/sağ türevleri, Win)
    if matches!(vk, 0 | 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if ctrl {
        parts.push("Control".into());
    }
    if alt {
        parts.push("Alt".into());
    }
    if shift {
        parts.push("Shift".into());
    }
    if win {
        parts.push("Super".into());
    }
    let name = key_name(vk)?;
    let is_fn = (0x70..=0x87).contains(&vk);
    if parts.is_empty() && !(allow_bare_function_key && is_fn) {
        return None;
    }
    parts.push(name);
    Some(parts.join("+"))
}

fn key_name(vk: u32) -> Option<String> {
    match vk {
        0x41..=0x5A => return Some(((vk as u8) as char).to_string()),
        0x30..=0x39 => return Some(((vk as u8) as char).to_string()),
        0x60..=0x69 => return Some(format!("num{}", vk - 0x60)),
        0x70..=0x87 => return Some(format!("F{}", vk - 0x70 + 1)),
        0x20 => return Some("Space".into()),
        0x1B => return Some("Esc".into()),
        0x26 => return Some("Up".into()),
        0x28 => return Some("Down".into()),
        0x25 => return Some("Left".into()),
        0x27 => return Some("Right".into()),
        0x0D => return Some("Enter".into()),
        0x08 => return Some("Backspace".into()),
        0x2E => return Some("Delete".into()),
        0x2D => return Some("Insert".into()),
        0x24 => return Some("Home".into()),
        0x23 => return Some("End".into()),
        0x21 => return Some("PageUp".into()),
        0x22 => return Some("PageDown".into()),
        0x09 => return Some("Tab".into()),
        _ => {}
    }
    let ch = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR) } & 0x7FFF;
    if ch > 32 && ch < 127 {
        return Some(if ch == '+' as u32 { "Plus".into() } else { char::from_u32(ch)?.to_string() });
    }
    None
}

/// Kullanıcıya gösterilecek kısa biçim ("Ctrl+Alt+1").
pub fn label(accelerator: &str) -> String {
    accelerator
        .replace("CommandOrControl", "Ctrl")
        .replace("Control", "Ctrl")
        .replace("Command", "Ctrl")
        .replace("Plus", "+")
        .replace("Super", "Win")
        .replace("num", "Num")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_accelerators_like_csharp() {
        assert_eq!(try_parse("Control+Alt+1"), Some((MOD_CONTROL | MOD_ALT, 0x31)));
        assert_eq!(try_parse("CommandOrControl+Shift+F5"), Some((MOD_CONTROL | MOD_SHIFT, 0x74)));
        assert_eq!(try_parse("Super + a"), Some((MOD_WIN, 0x41)));
        assert_eq!(try_parse("Control++"), Some((MOD_CONTROL, unsafe { (VkKeyScanW('+' as u16) & 0xFF) as u32 })));
        assert_eq!(try_parse("Alt+num7"), Some((MOD_ALT, 0x67)));
        assert_eq!(try_parse("Ctrl+Plus"), Some((MOD_CONTROL, 0xBB)));
        assert_eq!(try_parse("F24"), Some((0, 0x87)));
        assert_eq!(try_parse("Control+Alt"), None);
        assert_eq!(try_parse("Control+F25"), None);
        assert_eq!(try_parse("  "), None);
    }

    #[test]
    fn key_events_and_labels() {
        assert_eq!(from_key_event(0x31, true, true, false, false, false).as_deref(), Some("Control+Alt+1"));
        assert_eq!(from_key_event(0x41, false, false, false, false, false), None);
        assert_eq!(from_key_event(0x74, false, false, false, false, true).as_deref(), Some("F5"));
        assert_eq!(from_key_event(0x11, true, false, false, false, false), None);
        assert_eq!(from_key_event(0x63, false, false, true, true, false).as_deref(), Some("Shift+Super+num3"));
        assert_eq!(label("Control+Alt+Plus"), "Ctrl+Alt++");
        assert_eq!(label("CommandOrControl+Super+num1"), "Ctrl+Win+Num1");
        assert!(normalize("Control + Alt+1") == normalize("control+alt+1"));
    }

    #[test]
    fn registers_and_unregisters() {
        let m = HotkeyManager::new();
        // Nadir kullanılan bir kombinasyon; başka uygulama tutuyorsa testi atla.
        let acc = "Control+Alt+Shift+Super+F23";
        if !m.register(acc, Arc::new(|| {})) {
            return;
        }
        assert!(m.is_registered("control+alt+shift+super+f23"));
        assert!(!m.register(acc, Arc::new(|| {})), "aynı kısayol iki kez kaydedilemez");
        m.unregister_all();
        assert!(!m.is_registered(acc));
        assert!(m.register(acc, Arc::new(|| {})));
    }
}
