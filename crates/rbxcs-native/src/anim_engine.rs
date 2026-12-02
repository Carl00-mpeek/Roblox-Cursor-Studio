//! Animasyonlu imleç motoru — C# `Animation/AnimEngine.cs`'in (eski native/cursor_helper.cpp)
//! Rust karşılığı; uygulamanın içindeki tek bir arka plan iş parçacığıdır.
//!
//!  1. .ANI (RIFF/ACON) dosyalarını elle ayrıştırır. Her kare kendi başına tam bir .ico/.cur
//!     dosyasıdır; baytları geçici dosyaya yazılıp gerçek Win32 yükleyicisine
//!     (LoadCursorFromFileW) verilir. Alfa/maske işini Windows yapar. Eski (alfa kanalı
//!     olmayan 1/4/8/24 bit) kareler yüklemede 32 bit alfalı imlece çevrilir.
//!  2. Kareyi DrawIconEx ile 32bpp DIB'e çizip UpdateLayeredWindow ile tıklamaları geçiren,
//!     her zaman üstte, gerçek piksel-alfalı bir pencereye basar.
//!  3. Hangi Roblox imleç durumunun (arrow/click/text/shiftlock) aktif olduğunu yalnızca
//!     herkese açık işletim sistemi sinyallerinden çıkarır (bellek okuma/hook YOK) ve
//!     sadece RobloxPlayerBeta.exe ön plandayken çizer.
//!
//! Kaynak kullanımı: iş parçacığı yalnızca bir animasyon atanmışken, tıklama sesi açıkken ya
//! da önizleme sırasında yaşar. Roblox ön planda değilken 200 ms'de bir uyanır ve zamanlayıcı
//! çözünürlüğünü (timeBeginPeriod) serbest bırakır.

use std::collections::HashMap;
use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use rbxcs_core::pngzip::{ascii, u32le};
use rbxcs_core::{bail, config, detector, Error, Result};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetDIBits,
    GetObjectW, ReleaseDC, SelectObject, BITMAP, DIB_RGB_COLORS,
};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyCursor, DrawIconEx, GetClientRect, GetCursorInfo, GetCursorPos, GetForegroundWindow,
    GetIconInfo, GetWindowThreadProcessId, LoadCursorFromFileW, LoadCursorW, CURSORINFO, CURSOR_SHOWING, DI_NORMAL,
    HCURSOR, ICONINFO, IDC_IBEAM,
};

use crate::win32::{self, bitmap_info_32, tick64, wide_path, LayeredWindow};

pub const STATE_ARROW: usize = 0;
pub const STATE_CLICK: usize = 1;
pub const STATE_TEXT: usize = 2;
pub const STATE_SHIFTLOCK: usize = 3;
pub const STATE_NAMES: [&str; 4] = ["arrow", "click", "text", "shiftlock"];

// marker değerleri: pngzip::make_transparent_png ile aynı olmalı.
const MARKER_UNREADABLE: i32 = -2;
const MARKER_REAL: i32 = -1;
const MARKER_HOVER: i32 = 3;
const MARKER_TEXT: i32 = 5;

const MAX_ANI_FILE: u64 = 16 * 1024 * 1024;

pub fn state_index(name: &str) -> Option<usize> {
    STATE_NAMES.iter().position(|s| *s == name)
}

/// C# `Math.Round` (çift sayıya yuvarlama) + `(int)` dönüşümü.
fn round_i(x: f64) -> i32 {
    x.round_ties_even() as i32
}

/// Bir durumun oynatma ayarları (C# `SetAni`/`Configure` parametreleri).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimSettings {
    pub scale: f64,
    pub speed: f64,
    /// 0 = .ani'nin kendi kare süreleri.
    pub fps: i32,
    pub hotspot_x: i32,
    pub hotspot_y: i32,
    pub center_auto: bool,
}

impl Default for AnimSettings {
    fn default() -> Self {
        AnimSettings { scale: 1.0, speed: 1.0, fps: 0, hotspot_x: -1, hotspot_y: -1, center_auto: true }
    }
}

struct Frame {
    cursor: HCURSOR,
}

struct StateAnim {
    frames: Vec<Frame>,
    /// Oynatma adımları: kare indeksi ve o adımın süresi (ms). ANI biçiminde `rate` değerleri
    /// `seq ` varsa adım başına, yoksa kare başına verilir; ikisi de adım listesine çevrilir.
    play_order: Vec<usize>,
    step_ms: Vec<f64>,
    native_w: i32,
    native_h: i32,
    hot_x: i32,
    hot_y: i32,
    loaded: bool,
    s: AnimSettings,
}

// HCURSOR'lar süreç genelidir; erişim her zaman `Inner::states` kilidi altında.
unsafe impl Send for StateAnim {}

impl StateAnim {
    fn new(s: AnimSettings) -> Self {
        StateAnim { frames: Vec::new(), play_order: Vec::new(), step_ms: Vec::new(), native_w: 32, native_h: 32, hot_x: 0, hot_y: 0, loaded: false, s }
    }

    fn clear(&mut self) {
        for f in self.frames.drain(..) {
            if !f.cursor.is_null() {
                unsafe { DestroyCursor(f.cursor) };
            }
        }
        self.play_order.clear();
        self.step_ms.clear();
        self.loaded = false;
    }

    fn ready(&self) -> bool {
        self.loaded && !self.frames.is_empty() && !self.play_order.is_empty() && self.play_order.len() == self.step_ms.len()
    }
}

impl Drop for StateAnim {
    fn drop(&mut self) {
        self.clear();
    }
}

pub type StateCallback = Arc<dyn Fn(&str) + Send + Sync>;
pub type ClickCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Life {
    alive: bool,
    shutdown: bool,
}

/// Algılama durumu: yalnızca döngü iş parçacığı kullanır (yeniden başlatmalar arasında korunur).
struct DetectCtx {
    marker_cache: HashMap<usize, i32>,
    marker_cache_cleared: u64,
    fg_hwnd: usize,
    fg_match: bool,
    hover_marker_seen: bool,
    blank_seen: bool,
    was_shiftlock: bool,
    suppress: bool,
    ibeam: usize,
}

struct Inner {
    states: Mutex<[StateAnim; 4]>,
    running: AtomicBool,
    overlay_enabled: AtomicBool,
    click_sound: AtomicBool,
    follow_ms: AtomicI32,
    preview_state: AtomicI32,
    preview_until: AtomicU64,
    life: Mutex<Life>,
    detect: Mutex<DetectCtx>,
    target_process: String,
    on_state: RwLock<Option<StateCallback>>,
    on_click: RwLock<Option<ClickCallback>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Animasyonlu imleç motoru. Klonlanabilir tutamaç; tüm klonlar aynı motoru paylaşır.
#[derive(Clone)]
pub struct AnimEngine {
    inner: Arc<Inner>,
}

impl Default for AnimEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimEngine {
    pub fn new() -> Self {
        let d = AnimSettings::default();
        AnimEngine {
            inner: Arc::new(Inner {
                states: Mutex::new([StateAnim::new(d), StateAnim::new(d), StateAnim::new(d), StateAnim::new(d)]),
                running: AtomicBool::new(false),
                overlay_enabled: AtomicBool::new(true),
                click_sound: AtomicBool::new(false),
                follow_ms: AtomicI32::new(8),
                preview_state: AtomicI32::new(-1),
                preview_until: AtomicU64::new(0),
                life: Mutex::new(Life::default()),
                detect: Mutex::new(DetectCtx {
                    marker_cache: HashMap::new(),
                    marker_cache_cleared: 0,
                    fg_hwnd: 0,
                    fg_match: false,
                    hover_marker_seen: false,
                    blank_seen: false,
                    was_shiftlock: false,
                    suppress: false,
                    ibeam: 0,
                }),
                target_process: detector::ROBLOX_PROCESS.to_string(),
                on_state: RwLock::new(None),
                on_click: RwLock::new(None),
            }),
        }
    }

    /// Algılanan durum değişince (motor iş parçacığından) çağrılır.
    pub fn on_state_changed(&self, cb: StateCallback) {
        *self.inner.on_state.write().unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Roblox ön plandayken her sol tık basışında (kenar tetiklemeli) çağrılır.
    pub fn on_click(&self, cb: ClickCallback) {
        *self.inner.on_click.write().unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    // ---------------- yaşam döngüsü ----------------

    /// Döngü iş parçacığı çalışıyor mu (testler/teşhis için).
    pub fn is_thread_alive(&self) -> bool {
        lock(&self.inner.life).alive
    }

    pub fn shutdown(&self) {
        {
            let mut l = lock(&self.inner.life);
            l.shutdown = true;
            self.inner.running.store(false, SeqCst);
        }
        let until = Instant::now() + Duration::from_millis(500);
        while lock(&self.inner.life).alive && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        for s in lock(&self.inner.states).iter_mut() {
            s.clear();
        }
    }

    // ---------------- komutlar ----------------
    pub fn set_follow_ms(&self, ms: i32) {
        self.inner.follow_ms.store(ms.clamp(1, 50), SeqCst);
    }

    pub fn set_enabled(&self, on: bool) {
        self.inner.overlay_enabled.store(on, SeqCst);
        if on {
            ensure_thread(&self.inner)
        } else {
            stop_if_idle(&self.inner)
        }
    }

    pub fn set_click_sound(&self, on: bool) {
        self.inner.click_sound.store(on, SeqCst);
        if on {
            ensure_thread(&self.inner)
        } else {
            stop_if_idle(&self.inner)
        }
    }

    /// .ani dosyasını yükler; başarısızsa açıklayıcı bir hata döner. Kare sayısını döndürür.
    pub fn set_ani(&self, state: &str, path: &Path, mut settings: AnimSettings) -> Result<usize> {
        let Some(idx) = state_index(state) else { bail!("bilinmeyen durum: {state}") };
        settings.fps = settings.fps.clamp(0, 1000);
        let fresh = parse_ani_file(path, settings)?;
        let n = fresh.frames.len();
        {
            let mut st = lock(&self.inner.states);
            st[idx] = fresh; // eski durum Drop ile imleçlerini serbest bırakır
        }
        ensure_thread(&self.inner);
        Ok(n)
    }

    pub fn configure(&self, state: &str, mut settings: AnimSettings) {
        let Some(idx) = state_index(state) else { return };
        settings.fps = settings.fps.clamp(0, 1000);
        lock(&self.inner.states)[idx].s = settings;
    }

    pub fn clear(&self, state: &str) {
        let Some(idx) = state_index(state) else { return };
        lock(&self.inner.states)[idx].clear();
        stop_if_idle(&self.inner);
    }

    pub fn is_loaded(&self, state: &str) -> bool {
        state_index(state).is_some_and(|i| lock(&self.inner.states)[i].ready())
    }

    /// Bir durumu Roblox'tan bağımsız olarak birkaç saniye masaüstünde gösterir.
    pub fn preview(&self, state: &str, ms: i32) -> bool {
        let Some(idx) = state_index(state) else { return false };
        if !self.is_loaded(state) {
            return false;
        }
        let ms = ms.clamp(500, 60_000) as u64;
        self.inner.preview_until.store(tick64() + ms, SeqCst);
        self.inner.preview_state.store(idx as i32, SeqCst);
        ensure_thread(&self.inner);
        true
    }
}

fn needed(inner: &Inner) -> bool {
    if inner.click_sound.load(SeqCst) || inner.preview_state.load(SeqCst) >= 0 {
        return true;
    }
    if !inner.overlay_enabled.load(SeqCst) {
        return false; // kapalı overlay için döngü çalışmaz
    }
    lock(&inner.states).iter().any(|s| s.loaded)
}

fn ensure_thread(inner: &Arc<Inner>) {
    let mut l = lock(&inner.life);
    if l.shutdown || !needed(inner) {
        return;
    }
    inner.running.store(true, SeqCst);
    // Çalışan döngü devam eder; çıkmak üzereyse çıkış kodu yeniden başlatır.
    if l.alive {
        return;
    }
    l.alive = true;
    let inner2 = Arc::clone(inner);
    let spawned = std::thread::Builder::new().name("AnimCursor".into()).spawn(move || thread_main(inner2));
    if let Err(e) = spawned {
        l.alive = false;
        inner.running.store(false, SeqCst);
        config::log_error(&format!("AnimCursor iş parçacığı başlatılamadı: {e}"));
    }
}

/// Artık bir işi kalmadıysa iş parçacığını durdurur (sıfır CPU).
fn stop_if_idle(inner: &Inner) {
    let _l = lock(&inner.life);
    if !needed(inner) {
        inner.running.store(false, SeqCst);
    }
}

fn thread_main(inner: Arc<Inner>) {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
    run_loop(&inner);
    let restart = {
        let mut l = lock(&inner.life);
        l.alive = false;
        let restart = inner.running.load(SeqCst) && !l.shutdown && needed(&inner);
        if !restart {
            inner.running.store(false, SeqCst);
        }
        restart
    };
    // Döngü kapanırken yeni bir iş geldiyse (ör. aynı anda set_ani) yeniden başla.
    if restart {
        ensure_thread(&inner);
    }
}

fn raise_state(inner: &Inner, name: &str) {
    let cb = inner.on_state.read().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(cb) = cb {
        cb(name);
    }
}

fn raise_click(inner: &Inner) {
    let cb = inner.on_click.read().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(cb) = cb {
        cb();
    }
}

fn key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

fn cursor_pos() -> POINT {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut pt) };
    pt
}

// ---------------- ana döngü ----------------
fn run_loop(inner: &Inner) {
    let mut ctx = lock(&inner.detect);
    let mut overlay = LayeredWindow::new();
    let mut hi_res = false;
    let sw = Instant::now();
    let mut last_frame_tick = 0.0f64;
    let mut last_fg_check = -1000.0f64;
    let mut current_state = STATE_ARROW;
    let mut frame_cursor = 0usize;
    let mut last_reported: Option<&'static str> = None;
    let (mut target_fg, mut was_target_fg, mut was_l_down) = (false, false, false);

    while inner.running.load(SeqCst) {
        win32::pump_messages();
        let now = sw.elapsed().as_secs_f64() * 1000.0;
        let tick = tick64();
        let preview = inner.preview_state.load(SeqCst);
        let in_preview = preview >= 0 && tick < inner.preview_until.load(SeqCst);
        if preview >= 0 && !in_preview {
            inner.preview_state.store(-1, SeqCst);
            stop_if_idle(inner);
            if !inner.running.load(SeqCst) {
                break;
            }
        }

        let new_state;
        if in_preview {
            new_state = preview as usize;
            ctx.suppress = false;
            was_target_fg = true;
        } else {
            if now - last_fg_check >= 150.0 {
                target_fg = ctx.is_target_foreground(&inner.target_process);
                last_fg_check = now;
            }
            if !target_fg {
                if was_target_fg {
                    overlay.hide();
                }
                was_target_fg = false;
                if hi_res {
                    unsafe { timeEndPeriod(1) };
                    hi_res = false;
                }
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            was_target_fg = true;
            new_state = ctx.detect_state(inner);

            if inner.click_sound.load(SeqCst) {
                let down = key_down(VK_LBUTTON);
                if down && !was_l_down {
                    raise_click(inner);
                }
                was_l_down = down;
            }
        }
        if !hi_res {
            unsafe { timeBeginPeriod(1) };
            hi_res = true;
        }

        if new_state != current_state {
            current_state = new_state;
            frame_cursor = 0;
            last_frame_tick = now;
        }
        let name = STATE_NAMES[current_state];
        if last_reported != Some(name) {
            last_reported = Some(name);
            raise_state(inner, name);
        }

        let mut presented = false;
        let mut want_sleep = inner.follow_ms.load(SeqCst);
        let pt = cursor_pos();
        {
            let states = lock(&inner.states);
            let anim = &states[current_state];
            if anim.ready() && !ctx.suppress && (inner.overlay_enabled.load(SeqCst) || in_preview) {
                let order_len = anim.play_order.len();
                let mut idx = anim.play_order[frame_cursor % order_len];
                let base_ms = if anim.s.fps > 0 { 1000.0 / anim.s.fps as f64 } else { anim.step_ms[frame_cursor % order_len] };
                let speed = if anim.s.speed > 0.005 { anim.s.speed } else { 1.0 };
                let frame_ms = (base_ms / speed).max(1.0);
                if now - last_frame_tick >= frame_ms {
                    frame_cursor = (frame_cursor + 1) % order_len;
                    // Zamanlayıcıyı tam bir kare ilerlet (titreşim animasyonu yavaşlatmasın);
                    // çok geride kaldıysak yeniden eşitle.
                    last_frame_tick += frame_ms;
                    if now - last_frame_tick > frame_ms * 2.0 {
                        last_frame_tick = now;
                    }
                    idx = anim.play_order[frame_cursor % order_len];
                }
                want_sleep = want_sleep.min(((frame_ms / 2.0) as i32).max(1));

                let draw_w = round_i(anim.native_w as f64 * anim.s.scale).max(1);
                let draw_h = round_i(anim.native_h as f64 * anim.s.scale).max(1);
                let (hsx, hsy) = if anim.s.center_auto {
                    (round_i(anim.native_w as f64 / 2.0), round_i(anim.native_h as f64 / 2.0))
                } else {
                    (
                        if anim.s.hotspot_x >= 0 { anim.s.hotspot_x } else { anim.hot_x },
                        if anim.s.hotspot_y >= 0 { anim.s.hotspot_y } else { anim.hot_y },
                    )
                };
                let hot_x = round_i(hsx as f64 * anim.s.scale);
                let hot_y = round_i(hsy as f64 * anim.s.scale);

                let dc = overlay.begin_frame(draw_w, draw_h);
                unsafe {
                    DrawIconEx(dc, 0, 0, anim.frames[idx].cursor, draw_w, draw_h, 0, null_mut(), DI_NORMAL);
                }
                overlay.present(pt.x - hot_x, pt.y - hot_y);
                presented = true;
            }
        }
        if !presented {
            overlay.hide();
        }
        std::thread::sleep(Duration::from_millis(want_sleep.max(1) as u64));
    }

    if hi_res {
        unsafe { timeEndPeriod(1) };
    }
    overlay.hide();
}

// ---------------- durum algılama ----------------
impl DetectCtx {
    fn is_target_foreground(&mut self, target: &str) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                return false;
            }
            if fg as usize == self.fg_hwnd {
                return self.fg_match;
            }
            self.fg_hwnd = fg as usize;
            self.fg_match = false;
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            if pid == 0 {
                return false;
            }
            self.fg_match = win32::process_image_path(pid)
                .and_then(|p| Path::new(&p).file_name().map(|f| f.to_string_lossy().eq_ignore_ascii_case(target)))
                .unwrap_or(false);
            self.fg_match
        }
    }

    /// İşletim sisteminin gösterdiği imlecin piksellerinden marker değerini okur.
    fn cursor_marker(&mut self, h: HCURSOR) -> i32 {
        let now = tick64();
        if now.saturating_sub(self.marker_cache_cleared) > 3000 {
            self.marker_cache.clear();
            self.marker_cache_cleared = now;
        }
        if let Some(&m) = self.marker_cache.get(&(h as usize)) {
            return m;
        }
        let mut marker = MARKER_UNREADABLE;
        unsafe {
            let mut ii: ICONINFO = std::mem::zeroed();
            if GetIconInfo(h, &mut ii) != 0 {
                let mut bm: BITMAP = std::mem::zeroed();
                if !ii.hbmColor.is_null()
                    && GetObjectW(ii.hbmColor, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut c_void) != 0
                    && bm.bmWidth > 0
                    && bm.bmHeight > 0
                    && bm.bmWidth <= 512
                    && bm.bmHeight <= 512
                {
                    let mut bmi = bitmap_info_32(bm.bmWidth, bm.bmHeight);
                    let mut px = vec![0u8; (bm.bmWidth * bm.bmHeight * 4) as usize];
                    let dc = GetDC(null_mut());
                    let got = GetDIBits(
                        dc,
                        ii.hbmColor,
                        0,
                        bm.bmHeight as u32,
                        px.as_mut_ptr() as *mut c_void,
                        &mut bmi,
                        DIB_RGB_COLORS,
                    );
                    ReleaseDC(null_mut(), dc);
                    if got == bm.bmHeight {
                        marker = classify(&px);
                    }
                }
                if !ii.hbmColor.is_null() {
                    DeleteObject(ii.hbmColor);
                }
                if !ii.hbmMask.is_null() {
                    DeleteObject(ii.hbmMask);
                }
            }
        }
        self.marker_cache.insert(h as usize, marker);
        marker
    }

    /// Durum tespiti (sezgisel; kasıtlı olarak belgelenmiştir):
    ///  - shiftlock: imleç gizli VE pencere ortasına park edilmiş. Gizli ama ortada değilse
    ///    (sağ tıkla kamera sürükleme) overlay hiç çizilmez.
    ///  - click: boşaltılmış ArrowCursor.png'ye gömülü görünmez marker (3); marker hiç
    ///    görülmediyse sol tuş basılı mı diye bakılır.
    ///  - text: IBeamCursor.png marker'ı (5) ya da gerçek sistem I-beam imleci.
    ///  - Roblox'un kendi görünür imleci ekrandaysa overlay gizlenir.
    ///
    /// Shift-lock, click'ten ÖNCE kontrol edilir (shift-lock'ta ateş ederken animasyon kesilmesin).
    fn detect_state(&mut self, inner: &Inner) -> usize {
        self.suppress = false;
        let mut ci: CURSORINFO = unsafe { std::mem::zeroed() };
        ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        let have = unsafe { GetCursorInfo(&mut ci) } != 0;
        let hidden = have && ((ci.flags & CURSOR_SHOWING) == 0 || ci.hCursor.is_null());

        if hidden {
            let pt = cursor_pos();
            let rmb = key_down(VK_RBUTTON);
            let centered = is_near_client_center(unsafe { GetForegroundWindow() }, pt);
            if centered && !(rmb && !self.was_shiftlock) {
                self.was_shiftlock = true;
                return STATE_SHIFTLOCK;
            }
            self.was_shiftlock = false;
            self.suppress = true;
            return STATE_ARROW;
        }
        self.was_shiftlock = false;

        let (click_has, any_ani) = {
            let st = lock(&inner.states);
            (st[STATE_CLICK].loaded, st.iter().any(|s| s.loaded))
        };

        let mut mk = MARKER_UNREADABLE;
        if any_ani && have && !ci.hCursor.is_null() {
            mk = self.cursor_marker(ci.hCursor);
            if mk >= 0 {
                self.blank_seen = true;
            }
            if mk == MARKER_HOVER {
                self.hover_marker_seen = true;
            }
            if mk == MARKER_REAL && self.blank_seen {
                self.suppress = true;
            }
        }

        if click_has {
            if mk == MARKER_HOVER {
                return STATE_CLICK;
            }
            if !self.hover_marker_seen && key_down(VK_LBUTTON) {
                return STATE_CLICK;
            }
        }
        if mk == MARKER_TEXT {
            return STATE_TEXT;
        }
        if have && !ci.hCursor.is_null() {
            if self.ibeam == 0 {
                self.ibeam = unsafe { LoadCursorW(null_mut(), IDC_IBEAM) } as usize;
            }
            if ci.hCursor as usize == self.ibeam {
                return STATE_TEXT;
            }
        }
        STATE_ARROW
    }
}

/// Herhangi bir bayt 15'ten büyükse gerçek görüntü; değilse en büyük bayt (0..15).
fn classify(px: &[u8]) -> i32 {
    let mut mx = 0;
    for &v in px {
        if v > 15 {
            return MARKER_REAL;
        }
        mx = mx.max(v);
    }
    mx as i32
}

fn is_near_client_center(hwnd: HWND, pt: POINT) -> bool {
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetClientRect(hwnd, &mut rc) == 0 {
            return false;
        }
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        if w <= 0 || h <= 0 {
            return false;
        }
        let mut c = POINT { x: rc.left + w / 2, y: rc.top + h / 2 };
        if ClientToScreen(hwnd, &mut c) == 0 {
            return false;
        }
        let (tol_x, tol_y) = ((w / 12).max(30), (h / 12).max(30));
        (pt.x - c.x).abs() <= tol_x && (pt.y - c.y).abs() <= tol_y
    }
}

// ---------------- .ANI ayrıştırma ----------------
fn parse_ani_file(path: &Path, settings: AnimSettings) -> Result<StateAnim> {
    let buf = match fs::metadata(path) {
        Ok(m) if m.len() > MAX_ANI_FILE => bail!("ANI dosyası çok büyük (en fazla 16 MB)."),
        Ok(_) => fs::read(path),
        Err(e) => Err(e),
    }
    .map_err(|e| Error::new(format!("ANI dosyası açılamadı: {} ({e})", path.display())))?;
    parse_ani(&buf, settings)
}

fn parse_ani(buf: &[u8], settings: AnimSettings) -> Result<StateAnim> {
    if buf.len() < 12 || ascii(buf, 0, 4) != b"RIFF" || ascii(buf, 8, 4) != b"ACON" {
        bail!("Geçersiz ANI (RIFF/ACON değil).");
    }
    // Kaynağı ne olursa olsun (paket ya da elle seçilen dosya) yapısal olarak tutarsız bir
    // dosya Windows'un imleç yükleyicisine hiç verilmez.
    if !rbxcs_core::pack_format::is_valid_ani_structure(buf) {
        bail!("Geçersiz ya da bozuk ANI dosyası.");
    }
    let len = buf.len() as u64;
    let (mut jif_rate, mut flags, mut cx, mut cy) = (0u32, 0u32, 0u32, 0u32);
    let mut rate = Vec::new();
    let mut seq = Vec::new();
    let mut icons: Vec<(usize, usize)> = Vec::new();

    let mut pos = 12u64;
    while pos + 8 <= len {
        let four = ascii(buf, pos as usize, 4);
        let size = u32le(buf, pos as usize + 4) as u64;
        let start = pos + 8;
        if size > len || start + size > len {
            break;
        }
        let s0 = start as usize;
        if four == b"anih" && size >= 36 {
            cx = u32le(buf, s0 + 12);
            cy = u32le(buf, s0 + 16);
            jif_rate = u32le(buf, s0 + 28);
            flags = u32le(buf, s0 + 32);
        } else if four == b"rate" {
            rate.extend((0..size as usize / 4).map(|i| u32le(buf, s0 + i * 4)));
        } else if four == b"seq " {
            seq.extend((0..size as usize / 4).map(|i| u32le(buf, s0 + i * 4)));
        } else if four == b"LIST" && size >= 4 && ascii(buf, s0, 4) == b"fram" {
            let (mut sub, end) = (start + 4, start + size);
            while sub + 8 <= end {
                let sf = ascii(buf, sub as usize, 4);
                let ss = u32le(buf, sub as usize + 4) as u64;
                let sd = sub + 8;
                if ss > len || sd + ss > end {
                    break;
                }
                if sf == b"icon" && icons.len() < 512 {
                    icons.push((sd as usize, ss as usize));
                }
                sub = sd + ss + (ss % 2);
            }
        }
        pos = start + size + (size % 2);
    }

    if icons.is_empty() {
        bail!("ANI içinde kare (icon chunk) bulunamadı.");
    }
    if flags != 0 && (flags & 1) == 0 {
        bail!("Desteklenmeyen ANI gövde biçimi (AF_ICON değil).");
    }

    let mut out = StateAnim::new(settings);
    // ANI kare indeksi → yüklenen kare indeksi (yüklenemeyen kareler atlanır; indeksler kaymasın).
    let mut frame_of: Vec<Option<usize>> = Vec::with_capacity(icons.len());
    for &(off, n) in &icons {
        let Some(lc) = load_cursor_from_bytes(&buf[off..off + n]) else {
            frame_of.push(None);
            continue;
        };
        frame_of.push(Some(out.frames.len()));
        out.frames.push(Frame { cursor: lc.cursor });
        if out.frames.len() == 1 {
            out.hot_x = lc.hot_x;
            out.hot_y = lc.hot_y;
            if lc.w > 0 && lc.h > 0 {
                out.native_w = lc.w;
                out.native_h = lc.h;
            } else if cx > 0 && cy > 0 {
                out.native_w = cx as i32;
                out.native_h = cy as i32;
            }
        }
    }
    if out.frames.is_empty() {
        bail!("Hiçbir kare yüklenemedi (bozuk/desteklenmeyen .ani).");
    }
    let (order, steps) = build_steps(&frame_of, &seq, &rate, jif_rate);
    out.play_order = order;
    out.step_ms = steps;
    if out.play_order.is_empty() {
        let ms = jiffies_to_ms(jif_rate);
        out.play_order = (0..out.frames.len()).collect();
        out.step_ms = vec![ms; out.frames.len()];
    }
    out.loaded = true;
    Ok(out)
}

fn jiffies_to_ms(j: u32) -> f64 {
    (if j == 0 { 4 } else { j }) as f64 * 1000.0 / 60.0
}

/// Oynatma adımlarını kurar. `seq ` varsa adımlar onun sırasıdır, yoksa kareler sırayla oynar.
/// `rate[k]` k. ADIMIN süresidir (yoksa `anih` içindeki varsayılan). Yüklenemeyen ya da aralık
/// dışı kareye giden adımlar atlanır.
fn build_steps(frame_of: &[Option<usize>], seq: &[u32], rate: &[u32], default_jiffies: u32) -> (Vec<usize>, Vec<f64>) {
    let ani_indices: Vec<usize> = if seq.is_empty() { (0..frame_of.len()).collect() } else { seq.iter().map(|&i| i as usize).collect() };
    let mut order = Vec::new();
    let mut steps = Vec::new();
    for (k, i) in ani_indices.into_iter().enumerate() {
        let Some(Some(f)) = frame_of.get(i) else { continue };
        order.push(*f);
        steps.push(jiffies_to_ms(rate.get(k).copied().unwrap_or(default_jiffies)));
    }
    (order, steps)
}

struct LoadedCursor {
    cursor: HCURSOR,
    hot_x: i32,
    hot_y: i32,
    w: i32,
    h: i32,
}

const FILE_SHARE_READ: u32 = 0x1;

fn temp_cursor_path() -> std::path::PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let n = COUNTER.fetch_add(1, SeqCst);
    let id = (nanos as u64) ^ ((std::process::id() as u64) << 32) ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    std::env::temp_dir().join(format!("rcs{:012x}.cur", id & 0xFFFF_FFFF_FFFF))
}

/// Bir .ico/.cur bayt bloğunu gerçek Win32 yükleyicisiyle HCURSOR'a çevirir.
fn load_cursor_from_bytes(data: &[u8]) -> Option<LoadedCursor> {
    // `create_new`: önceden yerleştirilmiş bir dosya/bağlantı yeniden kullanılmaz. Yazarken
    // başka süreçlerin yazmasına/silmesine izin verilmez.
    let tmp = temp_cursor_path();
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(FILE_SHARE_READ)
        .open(&tmp)
        .and_then(|mut f| f.write_all(data));
    if written.is_err() {
        return None;
    }
    let wp = wide_path(&tmp);
    let mut hc = unsafe { LoadCursorFromFileW(wp.as_ptr()) };
    let _ = fs::remove_file(&tmp);
    if hc.is_null() {
        return None;
    }
    let (mut hot_x, mut hot_y, mut w, mut h) = (0, 0, 0, 0);
    unsafe {
        let mut ii: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hc, &mut ii) != 0 {
            hot_x = ii.xHotspot as i32;
            hot_y = ii.yHotspot as i32;
            let bmp = if !ii.hbmColor.is_null() { ii.hbmColor } else { ii.hbmMask };
            let mut bm: BITMAP = std::mem::zeroed();
            if GetObjectW(bmp, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut c_void) != 0 {
                w = bm.bmWidth;
                h = if !ii.hbmColor.is_null() { bm.bmHeight } else { bm.bmHeight / 2 };
                if ii.hbmColor.is_null() || bm.bmBitsPixel < 32 {
                    // Alfa kanalı olmayan eski kare: 32 bit alfalı imlece çevir.
                    let converted = legacy_to_alpha_cursor(hc, w, h, hot_x, hot_y);
                    if !converted.is_null() {
                        DestroyCursor(hc);
                        hc = converted;
                    }
                }
            }
            if !ii.hbmColor.is_null() {
                DeleteObject(ii.hbmColor);
            }
            if !ii.hbmMask.is_null() {
                DeleteObject(ii.hbmMask);
            }
        }
    }
    Some(LoadedCursor { cursor: hc, hot_x, hot_y, w, h })
}

/// Kareyi beyaz ve siyah zemine ayrı ayrı çizer: iki çizimde aynı kalan pikseller opaktır,
/// zemine göre değişenler şeffaftır. Sonuç 32 bit alfalı yeni bir imleçtir.
fn legacy_to_alpha_cursor(hc: HCURSOR, w: i32, h: i32, hot_x: i32, hot_y: i32) -> HCURSOR {
    if w <= 0 || h <= 0 || w > 256 || h > 256 {
        return null_mut();
    }
    let (Some(white), Some(black)) = (render_on(hc, w, h, 0xFFFF_FFFF), render_on(hc, w, h, 0xFF00_0000)) else {
        return null_mut();
    };
    unsafe {
        let bmi = bitmap_info_32(w, h);
        let screen = GetDC(null_mut());
        let mut bits = null_mut();
        let color = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), screen);
        if color.is_null() {
            return null_mut();
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
        for (i, d) in dst.iter_mut().enumerate() {
            let (a, b) = (white[i] & 0xFF_FFFF, black[i] & 0xFF_FFFF);
            *d = if a == b { 0xFF00_0000 | a } else { 0 }; // zemine bağlı piksel = şeffaf
        }
        let mask = CreateBitmap(w, h, 1, 1, std::ptr::null());
        let info = ICONINFO { fIcon: 0, xHotspot: hot_x as u32, yHotspot: hot_y as u32, hbmMask: mask, hbmColor: color };
        let result = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        result
    }
}

fn render_on(hc: HCURSOR, w: i32, h: i32, bg: u32) -> Option<Vec<u32>> {
    unsafe {
        let bmi = bitmap_info_32(w, h);
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        ReleaseDC(null_mut(), screen);
        let mut bits = null_mut();
        let dib = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if dib.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, dib);
        let p = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
        p.fill(bg);
        DrawIconEx(dc, 0, 0, hc, w, h, 0, null_mut(), DI_NORMAL);
        let result = p.to_vec();
        SelectObject(dc, old);
        DeleteObject(dib);
        DeleteDC(dc);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_markers() {
        assert_eq!(classify(&[0, 0, 0, 0]), 0);
        assert_eq!(classify(&[3, 0, 3, 3]), 3);
        assert_eq!(classify(&[5, 16, 0, 0]), MARKER_REAL);
    }

    #[test]
    fn steps_follow_seq_and_skip_broken_frames() {
        // 3 ANI karesi; 1. kare yüklenemedi → yüklenen indeksler 0, -, 1
        let frame_of = [Some(0), None, Some(1)];
        // seq yok: rate kare başına; bozuk kare atlanır ama süreler doğru kareye kalır
        let (o, s) = build_steps(&frame_of, &[], &[6, 12, 18], 3);
        assert_eq!(o, vec![0, 1]);
        assert_eq!(s, vec![100.0, 300.0]);
        // seq var: rate ADIM başına
        let (o, s) = build_steps(&frame_of, &[2, 0, 1, 2, 9], &[60, 30, 6, 0], 6);
        assert_eq!(o, vec![1, 0, 1]);
        assert_eq!(s, vec![1000.0, 500.0, 1000.0 * 4.0 / 60.0]);
        // rate yok: varsayılan
        let (_, s) = build_steps(&frame_of, &[0], &[], 0);
        assert_eq!(s, vec![1000.0 * 4.0 / 60.0]);
    }

    #[test]
    fn rejects_non_ani() {
        assert!(parse_ani(b"RIFF\0\0\0\0WAVEfmt ", AnimSettings::default()).is_err());
        assert!(parse_ani(b"RIFF\x04\0\0\0ACON", AnimSettings::default()).is_err());
    }

    /// 24 bit (alfa kanalsız) tek kare .cur: 32×32, kırmızı, tamamen opak (AND maskesi 0).
    fn legacy_cur() -> Vec<u8> {
        let mut dib = Vec::new();
        for v in [40u32, 32, 64] {
            dib.extend_from_slice(&v.to_le_bytes());
        }
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&24u16.to_le_bytes());
        dib.extend_from_slice(&[0u8; 24]);
        for _ in 0..32 * 32 {
            dib.extend_from_slice(&[0, 0, 255]); // BGR
        }
        dib.extend_from_slice(&[0u8; 32 * 4]);
        let mut cur = Vec::new();
        for v in [0u16, 2, 1] {
            cur.extend_from_slice(&v.to_le_bytes());
        }
        cur.extend_from_slice(&[32, 32, 0, 0]);
        cur.extend_from_slice(&3u16.to_le_bytes());
        cur.extend_from_slice(&4u16.to_le_bytes());
        cur.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        cur.extend_from_slice(&22u32.to_le_bytes());
        cur.extend_from_slice(&dib);
        cur
    }

    fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(data);
        if data.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    #[test]
    fn legacy_frames_become_alpha_cursors() {
        let cur = legacy_cur();
        let mut anih = Vec::new();
        for v in [36u32, 2, 2, 0, 0, 0, 0, 5, 1] {
            anih.extend_from_slice(&v.to_le_bytes());
        }
        let mut fram = b"fram".to_vec();
        fram.extend(chunk(b"icon", &cur));
        fram.extend(chunk(b"icon", &cur));
        let mut body = b"ACON".to_vec();
        body.extend(chunk(b"anih", &anih));
        body.extend(chunk(b"seq ", &[1, 0, 0, 0, 1, 0, 0, 0, 7, 0, 0, 0]));
        body.extend(chunk(b"LIST", &fram));
        let ani = chunk(b"RIFF", &body);

        let a = parse_ani(&ani, AnimSettings::default()).expect("eski .ani");
        assert_eq!(a.frames.len(), 2);
        assert_eq!((a.native_w, a.native_h, a.hot_x, a.hot_y), (32, 32, 3, 4));
        assert_eq!(a.play_order, vec![1, 1]); // 7 aralık dışı → atlanır
        assert!(a.step_ms.iter().all(|ms| (ms - 5000.0 / 60.0).abs() < 1e-9));
        // Dönüştürülmüş kare 32 bit renkli bitmap taşımalı ve opak kırmızı çizilmeli.
        let px = render_on(a.frames[0].cursor, 32, 32, 0xFF00_FF00).unwrap();
        assert!(px.iter().all(|&p| p & 0xFF_FFFF == 0xFF_0000), "piksel: {:08x}", px[0]);
        unsafe {
            let mut ii: ICONINFO = std::mem::zeroed();
            assert!(GetIconInfo(a.frames[0].cursor, &mut ii) != 0);
            let mut bm: BITMAP = std::mem::zeroed();
            GetObjectW(ii.hbmColor, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut c_void);
            assert_eq!(bm.bmBitsPixel, 32);
            DeleteObject(ii.hbmColor);
            DeleteObject(ii.hbmMask);
        }
    }

    #[test]
    fn parses_windows_ani() {
        let p = Path::new(r"C:\Windows\Cursors\aero_busy.ani");
        if !p.is_file() {
            return;
        }
        let a = parse_ani_file(p, AnimSettings::default()).expect("aero_busy.ani");
        assert!(a.loaded && a.frames.len() > 1 && a.native_w > 0 && !a.play_order.is_empty());
    }
}
