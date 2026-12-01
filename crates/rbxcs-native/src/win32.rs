//! C# `Native/Win32.cs` karşılığı: küçük Win32 yardımcıları ve saydam, tıklamaları geçiren,
//! her zaman üstte, odak çalmayan katmanlı pencere (`LayeredWindow`). Hepsi her Windows
//! kurulumunda bulunan sistem DLL'lerinden (user32, gdi32, kernel32, winmm) gelir.

use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Once;

use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromPoint, ReleaseDC,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, QueryFullProcessImageNameW, SetProcessWorkingSetSize, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassExW, SetWindowPos,
    ShowWindow, TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// NUL ile biten UTF-16 dizgi.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

pub fn tick64() -> u64 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

/// Bir sürecin exe dosyasının tam yolu; erişilemezse `None`.
pub fn process_image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size) != 0;
        CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..size as usize]))
    }
}

/// Fare imlecinin bulunduğu monitörün ekran dikdörtgeni (fiziksel piksel).
pub fn monitor_rect_at(pt: POINT) -> RECT {
    unsafe {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
            return mi.rcMonitor;
        }
    }
    RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
}

/// Çalışma kümesini işletim sistemine geri verir (tepsiye küçültünce).
pub fn trim_working_set() {
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Yukarıdan aşağı 32bpp DIB için BITMAPINFO.
pub fn bitmap_info_32(w: i32, h: i32) -> BITMAPINFO {
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h; // yukarıdan aşağı
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi
}

/// Bekleyen pencere mesajlarını işler (pencerenin sahibi olan iş parçacığından çağrılmalı).
pub fn pump_messages() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

const CLASS_NAME: &str = "RBXCursorStudioOverlay";
static REGISTER: Once = Once::new();

/// Saydam, tıklamaları geçiren, her zaman üstte, odak çalmayan katmanlı pencere.
/// Animasyonlu imleç ve imleç izi efekti bunu kullanır. Pencere hangi iş parçacığında
/// oluşturulduysa mesajları da o iş parçacığında işlenmelidir (bu yüzden `Send` değildir).
pub struct LayeredWindow {
    hwnd: HWND,
    visible: bool,
    // Yeniden kullanılan DIB (her karede yeni bitmap ayırmamak için).
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut c_void,
    dib_w: i32,
    dib_h: i32,
}

impl LayeredWindow {
    pub fn new() -> Self {
        unsafe {
            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide(CLASS_NAME);
            REGISTER.call_once(|| {
                let mut wc: WNDCLASSEXW = std::mem::zeroed();
                wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
                wc.lpfnWndProc = Some(DefWindowProcW);
                wc.hInstance = inst;
                wc.lpszClassName = class.as_ptr();
                RegisterClassExW(&wc);
            });
            let empty = wide("");
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                class.as_ptr(),
                empty.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                inst,
                null_mut(),
            );
            LayeredWindow {
                hwnd,
                visible: false,
                mem_dc: null_mut(),
                dib: null_mut(),
                old_bmp: null_mut(),
                bits: null_mut(),
                dib_w: 0,
                dib_h: 0,
            }
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// w×h boyutunda, sıfırlanmış 32bpp (önceden çarpılmış BGRA) tuval hazırlar; çizim için
    /// bellek DC'sini döndürür. Pikseller `pixels_mut()` ile de doğrudan yazılabilir.
    pub fn begin_frame(&mut self, w: i32, h: i32) -> HDC {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            if self.mem_dc.is_null() {
                let screen = GetDC(null_mut());
                self.mem_dc = CreateCompatibleDC(screen);
                ReleaseDC(null_mut(), screen);
            }
            if w != self.dib_w || h != self.dib_h || self.dib.is_null() {
                if !self.dib.is_null() {
                    SelectObject(self.mem_dc, self.old_bmp);
                    DeleteObject(self.dib);
                }
                let bmi = bitmap_info_32(w, h);
                let mut bits = null_mut();
                self.dib = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if self.dib.is_null() {
                    self.bits = null_mut();
                    self.dib_w = 0;
                    self.dib_h = 0;
                    return self.mem_dc;
                }
                self.bits = bits;
                self.old_bmp = SelectObject(self.mem_dc, self.dib);
                self.dib_w = w;
                self.dib_h = h;
            }
            if !self.bits.is_null() {
                std::ptr::write_bytes(self.bits as *mut u8, 0, (w * h * 4) as usize);
            }
        }
        self.mem_dc
    }

    /// Geçerli tuvalin pikselleri (BGRA, önceden çarpılmış alfa); tuval yoksa boş.
    pub fn pixels_mut(&mut self) -> &mut [u32] {
        if self.bits.is_null() {
            return &mut [];
        }
        unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u32, (self.dib_w * self.dib_h) as usize) }
    }

    /// `begin_frame` ile çizilen tuvali ekrana (x,y) konumunda basar.
    pub fn present(&mut self, x: i32, y: i32) {
        if self.dib.is_null() {
            return;
        }
        unsafe {
            let screen = GetDC(null_mut());
            let dst = POINT { x, y };
            let src = POINT { x: 0, y: 0 };
            let size = SIZE { cx: self.dib_w, cy: self.dib_h };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(self.hwnd, screen, &dst, &size, self.mem_dc, &src, 0, &blend, ULW_ALPHA);
            ReleaseDC(null_mut(), screen);
            if !self.visible {
                self.visible = true;
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Default for LayeredWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LayeredWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.dib.is_null() {
                SelectObject(self.mem_dc, self.old_bmp);
                DeleteObject(self.dib);
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
            }
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
        }
    }
}
