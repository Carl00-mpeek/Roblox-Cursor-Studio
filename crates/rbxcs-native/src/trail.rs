//! C# `Effects/TrailOverlay.cs` karşılığı: opsiyonel "imleç izi" efekti.
//!
//! Tek bir arka plan iş parçacığı, izi yalnızca kapladığı küçük dikdörtgen kadar bir katmanlı
//! pencereye çizer; fare durunca ve iz söndüğünde pencere gizlenir ve döngü yavaşlar. C#
//! sürümü GDI+ kullanıyordu; burada aynı şekiller (kenar yumuşatmalı daire, çokgen, Bezier
//! yolları) küçük bir yazılım rasterleştiricisiyle doğrudan önceden çarpılmış BGRA tuvale çizilir.
//!
//! Pencere hiçbir zaman odak almaz ve tıklamaları geçirir (WS_EX_TRANSPARENT|NOACTIVATE).

use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rbxcs_core::config::TRAIL_STYLES;
use rbxcs_core::json::{to_number, truthy, JObj, JObjExt};
use rbxcs_core::detector;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::win32::{pump_messages, LayeredWindow};

pub const STYLES: [&str; 7] = TRAIL_STYLES;
const DEFAULT_COLOR: Rgb = Rgb(225, 29, 72);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

struct Settings {
    wanted: bool,
    everywhere: bool,
    color: Rgb,
    style: &'static str,
    length: usize,
    thread: Option<JoinHandle<()>>,
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static GAME_ON: AtomicBool = AtomicBool::new(false);
/// Oyun izleyicisinin kuşağı; değişince eski izleyici iş parçacığı kendiliğinden biter.
static WATCH_GEN: AtomicU64 = AtomicU64::new(0);
static WATCHING: AtomicBool = AtomicBool::new(false);

fn gate() -> MutexGuard<'static, Settings> {
    static G: OnceLock<Mutex<Settings>> = OnceLock::new();
    G.get_or_init(|| {
        Mutex::new(Settings {
            wanted: false,
            everywhere: false,
            color: DEFAULT_COLOR,
            style: "classic",
            length: 14,
            thread: None,
        })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

/// Tek giriş noktası: config değerlerine göre efekti açar/kapatır/yapılandırır.
pub fn apply_from_config(cfg: &JObj) {
    let (wanted, everywhere) = {
        let mut g = gate();
        g.wanted = truthy(cfg.get("trailEnabled"));
        g.everywhere = truthy(cfg.get("trailEverywhere"));
        g.color = parse_hex(cfg.str_or("trailColor", "#e11d48"));
        g.length = (to_number(cfg.get("trailLength"), 14.0) as i32).clamp(2, 60) as usize;
        let st = cfg.str_or("trailStyle", "classic");
        g.style = STYLES.iter().copied().find(|s| *s == st).unwrap_or("classic");
        (g.wanted, g.everywhere)
    };
    if wanted && !everywhere {
        start_game_watch();
    } else {
        stop_game_watch();
    }
    apply_state();
}

pub fn stop() {
    gate().wanted = false;
    stop_game_watch();
    apply_state();
}

/// Çizim iş parçacığı çalışıyor mu (tanılama/deneme için).
pub fn is_running() -> bool {
    gate().thread.as_ref().is_some_and(|t| !t.is_finished())
}

fn apply_state() {
    let mut g = gate();
    let should_run = g.wanted && (g.everywhere || GAME_ON.load(Ordering::SeqCst));
    if should_run {
        if RUNNING.load(Ordering::SeqCst) && g.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        RUNNING.store(true, Ordering::SeqCst);
        g.thread = std::thread::Builder::new().name("CursorTrail".into()).spawn(run_loop).ok();
    } else {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

// ---- oyun algılama: yalnızca iz açık + "her yerde" kapalıyken, 3 sn'de bir ----
fn start_game_watch() {
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let gen = WATCH_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = std::thread::Builder::new().name("TrailGameWatch".into()).spawn(move || {
        while WATCH_GEN.load(Ordering::SeqCst) == gen {
            let running = detector::is_roblox_running();
            if WATCH_GEN.load(Ordering::SeqCst) != gen {
                break;
            }
            if running != GAME_ON.load(Ordering::SeqCst) {
                GAME_ON.store(running, Ordering::SeqCst);
                apply_state();
            }
            for _ in 0..30 {
                if WATCH_GEN.load(Ordering::SeqCst) != gen {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
}

fn stop_game_watch() {
    if WATCHING.swap(false, Ordering::SeqCst) {
        WATCH_GEN.fetch_add(1, Ordering::SeqCst);
    }
    GAME_ON.store(false, Ordering::SeqCst);
}

pub fn parse_hex(h: &str) -> Rgb {
    let h = h.trim_start_matches('#');
    if h.len() == 6 && h.is_ascii() {
        let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        if let (Some(r), Some(g), Some(b)) = (p(0), p(2), p(4)) {
            return Rgb(r, g, b);
        }
    }
    DEFAULT_COLOR
}

// ---------------- çizim döngüsü ----------------

const MAX_PARTS: usize = 320;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Star,
    Sparkle,
    Smoke,
    Fire,
    Heart,
}

#[derive(Clone, Debug)]
struct Particle {
    kind: Kind,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    age: f64,
    life: f64,
    rot: f64,
    spin: f64,
    size: f64,
    grow: f64,
}

/// Küçük, hızlı xorshift üreteci (C#'taki `Random` yerine; görsel amaçlı).
struct Rng(u64);

impl Rng {
    fn new() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Rng(seed | 1)
    }
    fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
    fn rnd(&mut self, a: f64, b: f64) -> f64 {
        a + self.next_f64() * (b - a)
    }
}

fn is_dot_style(style: &str) -> bool {
    style == "classic" || style == "rainbow"
}

fn run_loop() {
    let mut win = LayeredWindow::new();
    let mut dots: Vec<(f64, f64)> = Vec::new();
    let mut parts: Vec<Particle> = Vec::new();
    let mut cur_style: Option<&'static str> = None;
    let mut hue = 0.0f64;
    let mut last: Option<(f64, f64)> = None;
    let start = Instant::now();
    let mut last_move = 0.0f64;
    let mut rng = Rng::new();

    while RUNNING.load(Ordering::SeqCst) {
        pump_messages();
        let (color, style, length) = {
            let g = gate();
            (g.color, g.style, g.length)
        };
        if cur_style != Some(style) {
            cur_style = Some(style);
            dots.clear();
            parts.clear();
        }

        let mut cp = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut cp);
        }
        let p = (cp.x as f64, cp.y as f64);
        let now = start.elapsed().as_secs_f64() * 1000.0;
        let moved = match last {
            None => true,
            Some(l) => (l.0 - p.0).abs() > 0.5 || (l.1 - p.1).abs() > 0.5,
        };
        if moved {
            last_move = now;
            if is_dot_style(style) {
                dots.push(p);
                while dots.len() > length {
                    dots.remove(0);
                }
            } else if let Some(l) = last {
                let (dx, dy) = (p.0 - l.0, p.1 - l.1);
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > 1.5 {
                    let steps = ((dist / 14.0).ceil() as i32).min(6);
                    for i in 1..=steps {
                        let f = i as f64 / steps as f64;
                        spawn(&mut parts, &mut rng, style, length, l.0 + dx * f, l.1 + dy * f, dx, dy);
                    }
                }
            }
            last = Some(p);
        }

        if dots.is_empty() && parts.is_empty() {
            win.hide();
            std::thread::sleep(Duration::from_millis(30));
            continue;
        }

        if is_dot_style(style) && !dots.is_empty() && now - last_move > 60.0 {
            dots.remove(0);
        }
        hue = (hue + 4.0) % 360.0;
        step_parts(&mut parts);
        render(&mut win, &dots, &parts, style, color, hue);
        std::thread::sleep(Duration::from_millis(30)); // ~33 fps
    }
    win.hide();
}

#[allow(clippy::too_many_arguments)]
fn spawn(parts: &mut Vec<Particle>, rng: &mut Rng, style: &str, length: usize, x: f64, y: f64, dx: f64, dy: f64) {
    if parts.len() > MAX_PARTS {
        return;
    }
    let life = 18.0 + length as f64 * 1.4;
    let b = |kind: Kind, rng: &mut Rng| Particle {
        kind,
        x,
        y,
        vx: 0.0,
        vy: 0.0,
        age: 0.0,
        life,
        rot: rng.rnd(0.0, std::f64::consts::TAU),
        spin: rng.rnd(-0.12, 0.12),
        size: 0.0,
        grow: 0.0,
    };
    match style {
        "stars" => {
            let mut q = b(Kind::Star, rng);
            q.vx = rng.rnd(-0.8, 0.8) - dx * 0.05;
            q.vy = rng.rnd(-0.8, 0.8) - dy * 0.05 + 0.15;
            q.size = rng.rnd(4.0, 9.0);
            parts.push(q);
        }
        "sparkles" => {
            let mut q = b(Kind::Sparkle, rng);
            q.life = life * 0.7;
            q.vx = rng.rnd(-1.2, 1.2);
            q.vy = rng.rnd(-1.2, 1.2);
            q.size = rng.rnd(3.0, 8.0);
            parts.push(q);
        }
        "smoke" => {
            let mut q = b(Kind::Smoke, rng);
            q.life = life * 1.3;
            q.vx = rng.rnd(-0.35, 0.35);
            q.vy = rng.rnd(-0.9, -0.25);
            q.size = rng.rnd(6.0, 11.0);
            q.grow = rng.rnd(0.25, 0.5);
            parts.push(q);
        }
        "fire" => {
            for _ in 0..2 {
                let mut q = b(Kind::Fire, rng);
                q.life = life * 0.55;
                q.vx = rng.rnd(-0.6, 0.6);
                q.vy = rng.rnd(-1.9, -0.6);
                q.size = rng.rnd(7.0, 13.0);
                parts.push(q);
            }
        }
        "hearts" => {
            let mut q = b(Kind::Heart, rng);
            q.vx = rng.rnd(-0.5, 0.5);
            q.vy = rng.rnd(-1.1, -0.3);
            q.size = rng.rnd(4.0, 8.0);
            q.spin = 0.0;
            q.rot = 0.0;
            parts.push(q);
        }
        _ => {}
    }
}

fn step_parts(parts: &mut Vec<Particle>) {
    parts.retain_mut(|q| {
        q.age += 1.0;
        if q.age >= q.life {
            return false;
        }
        q.x += q.vx;
        q.y += q.vy;
        q.rot += q.spin;
        if q.kind == Kind::Fire {
            q.vx *= 0.98;
        }
        true
    });
}

fn radius(q: &Particle) -> f64 {
    let t = q.age / q.life;
    match q.kind {
        Kind::Smoke => q.size + q.age * q.grow,
        Kind::Sparkle => q.size * 1.6,
        Kind::Heart => q.size * 1.7,
        _ => q.size * (1.0 - t * 0.3) + 1.0,
    }
}

fn render(win: &mut LayeredWindow, dots: &[(f64, f64)], parts: &[Particle], style: &str, color: Rgb, hue: f64) {
    // İzin kapladığı alanı bul; pencere yalnızca bu kadar büyük olur.
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut inc = |x: f64, y: f64, r: f64| {
        min_x = min_x.min(x - r);
        min_y = min_y.min(y - r);
        max_x = max_x.max(x + r);
        max_y = max_y.max(y + r);
    };
    for d in dots {
        inc(d.0, d.1, 9.0);
    }
    for q in parts {
        inc(q.x, q.y, radius(q) + 2.0);
    }
    if max_x < min_x {
        win.hide();
        return;
    }
    let (ox, oy) = (min_x.floor() as i32, min_y.floor() as i32);
    // Boyutu 32'nin katına yuvarla: her karede DIB yeniden ayrılmasın.
    let w = (((max_x - ox as f64).ceil() as i32 + 32) / 32 * 32).min(4096);
    let h = (((max_y - oy as f64).ceil() as i32 + 32) / 32 * 32).min(4096);
    win.begin_frame(w, h);
    {
        let px = win.pixels_mut();
        if px.len() != (w * h) as usize {
            return;
        }
        let mut c = Canvas { px, w, h, ox: ox as f64, oy: oy as f64 };
        let n = dots.len();
        for (i, d) in dots.iter().enumerate() {
            let t = (i + 1) as f64 / n as f64;
            let a = (255.0 * (0.06 + t * 0.5).max(0.0)) as i32;
            let col = if style == "rainbow" { from_hsl((hue + i as f64 * 12.0) % 360.0, 1.0, 0.6) } else { color };
            let r = 2.0 + t * 6.0;
            c.fill_circle(d.0, d.1, r, Rgba::of(a, col));
        }
        for q in parts {
            draw_particle(&mut c, q, color);
        }
    }
    win.present(ox, oy);
}

fn alpha(v: f64) -> i32 {
    ((v * 255.0) as i32).clamp(0, 255)
}

fn draw_particle(c: &mut Canvas, q: &Particle, color: Rgb) {
    let t = q.age / q.life;
    let a = 1.0 - t;
    let (x, y) = (q.x, q.y);
    match q.kind {
        Kind::Star => c.fill_path(&star(x, y, q.size * (1.0 - t * 0.5), q.rot), Rgba::of(alpha(a * 0.95), color)),
        Kind::Sparkle => {
            c.fill_path(&sparkle(x, y, q.size * 1.6 * (1.0 - t * 0.4), q.rot), Rgba::of(alpha(a * 0.6), color));
            c.fill_path(&sparkle(x, y, q.size * (1.0 - t * 0.4), q.rot), Rgba::of(alpha(a), Rgb(255, 255, 255)));
        }
        Kind::Smoke => radial(
            c,
            x,
            y,
            q.size + q.age * q.grow,
            &[Rgba::new(0, 120, 125, 135), Rgba::new(alpha(a * 0.42), 170, 175, 185)],
            &[0.0, 1.0],
        ),
        Kind::Fire => radial(
            c,
            x,
            y,
            q.size * (1.0 - t * 0.8),
            &[Rgba::new(0, 200, 30, 10), Rgba::new(alpha(a * 0.8), 255, 140, 30), Rgba::new(alpha(a), 255, 240, 150)],
            &[0.0, 0.55, 1.0],
        ),
        Kind::Heart => c.fill_path(&heart(x, y, q.size * (1.0 - t * 0.3)), Rgba::of(alpha(a * 0.9), color)),
    }
}

fn star(x: f64, y: f64, r: f64, rot: f64) -> Vec<(f64, f64)> {
    (0..10)
        .map(|i| {
            let rad = if i % 2 == 0 { r } else { r * 0.45 };
            let ang = rot + PI / 5.0 * i as f64 - PI / 2.0;
            (x + ang.cos() * rad, y + ang.sin() * rad)
        })
        .collect()
}

/// Dört sivri uçlu yıldız: her kenar merkeze doğru kavisli.
fn sparkle(x: f64, y: f64, r: f64, rot: f64) -> Vec<(f64, f64)> {
    let (c, s) = (rot.cos(), rot.sin());
    let p = |px: f64, py: f64| (x + px * c - py * s, y + px * s + py * c);
    let (top, right, bottom, left, mid) = (p(0.0, -r), p(r, 0.0), p(0.0, r), p(-r, 0.0), p(0.0, 0.0));
    let lerp = |a: (f64, f64), b: (f64, f64)| (a.0 + (b.0 - a.0) * 2.0 / 3.0, a.1 + (b.1 - a.1) * 2.0 / 3.0);
    let mut path = Vec::new();
    for (a, b) in [(top, right), (right, bottom), (bottom, left), (left, top)] {
        bezier(&mut path, a, lerp(a, mid), lerp(b, mid), b);
    }
    path
}

fn heart(x: f64, y: f64, size: f64) -> Vec<(f64, f64)> {
    let r = size;
    let mut path = Vec::new();
    bezier(&mut path, (x, y + r * 0.9), (x - r * 1.6, y - r * 0.2), (x - r * 0.7, y - r * 1.2), (x, y - r * 0.4));
    bezier(&mut path, (x, y - r * 0.4), (x + r * 0.7, y - r * 1.2), (x + r * 1.6, y - r * 0.2), (x, y + r * 0.9));
    path
}

/// Kübik Bezier eğrisini düz parçalara böler (başlangıç noktası dahil, bitiş noktası dahil).
fn bezier(out: &mut Vec<(f64, f64)>, p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64)) {
    const SEG: usize = 10;
    let start = if out.last() == Some(&p0) { 1 } else { 0 };
    for i in start..=SEG {
        let t = i as f64 / SEG as f64;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push((a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1));
    }
}

/// Yumuşak radyal gradyan (konum 0 = kenar, 1 = merkez), iç içe yarı saydam dairelerle.
fn radial(c: &mut Canvas, x: f64, y: f64, rad: f64, colors: &[Rgba], positions: &[f64]) {
    if rad < 0.5 {
        return;
    }
    const RINGS: i32 = 6;
    for k in 0..RINGS {
        let t = k as f64 / (RINGS - 1) as f64; // 0 = dış halka, 1 = merkez
        let r = rad * (1.0 - k as f64 / RINGS as f64);
        let col = sample(colors, positions, t);
        let a = ((col.a as f32 * 1.6 / RINGS as f32) as i32).min(255);
        if a <= 0 {
            continue;
        }
        c.fill_circle(x, y, r, Rgba { a: a as u8, ..col });
    }
}

fn sample(colors: &[Rgba], positions: &[f64], t: f64) -> Rgba {
    for i in 1..positions.len() {
        if t > positions[i] {
            continue;
        }
        let span = positions[i] - positions[i - 1];
        let f = if span <= 0.0 { 0.0 } else { (t - positions[i - 1]) / span } as f32;
        let (a, b) = (colors[i - 1], colors[i]);
        let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f) as i32 as u8;
        return Rgba { a: l(a.a, b.a), r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b) };
    }
    colors[colors.len() - 1]
}

/// C# `ImageIO.HslToRgb` ile aynı (h derece cinsinden).
pub fn from_hsl(h_deg: f64, s: f64, l: f64) -> Rgb {
    let h = h_deg / 360.0;
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        (hue2rgb(p, q, h + 1.0 / 3.0), hue2rgb(p, q, h), hue2rgb(p, q, h - 1.0 / 3.0))
    };
    let cv = |v: f64| (v * 255.0).round_ties_even() as i32 as u8;
    Rgb(cv(r), cv(g), cv(b))
}

fn hue2rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 0.5 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

// ---------------- küçük yazılım rasterleştiricisi ----------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rgba {
    a: u8,
    r: u8,
    g: u8,
    b: u8,
}

impl Rgba {
    fn new(a: i32, r: u8, g: u8, b: u8) -> Self {
        Rgba { a: a.clamp(0, 255) as u8, r, g, b }
    }
    fn of(a: i32, c: Rgb) -> Self {
        Self::new(a, c.0, c.1, c.2)
    }
}

/// Önceden çarpılmış BGRA tuval; koordinatlar ekran koordinatıdır, (ox,oy) tuvalin sol üstü.
/// GDI+ varsayılanı gibi piksel merkezleri tamsayı koordinatlardadır.
struct Canvas<'a> {
    px: &'a mut [u32],
    w: i32,
    h: i32,
    ox: f64,
    oy: f64,
}

impl Canvas<'_> {
    #[inline]
    fn blend(&mut self, x: i32, y: i32, c: Rgba, coverage: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || coverage <= 0.0 {
            return;
        }
        let sa = c.a as f32 / 255.0 * coverage.min(1.0);
        if sa <= 0.0 {
            return;
        }
        let i = (y * self.w + x) as usize;
        let d = self.px[i];
        let inv = 1.0 - sa;
        let ch = |shift: u32, s: u8| -> u32 {
            let dv = ((d >> shift) & 0xFF) as f32;
            ((s as f32 * sa + dv * inv).round() as u32).min(255) << shift
        };
        let da = ((d >> 24) & 0xFF) as f32;
        let a = ((255.0 * sa + da * inv).round() as u32).min(255) << 24;
        self.px[i] = a | ch(16, c.r) | ch(8, c.g) | ch(0, c.b);
    }

    fn fill_circle(&mut self, cx: f64, cy: f64, r: f64, c: Rgba) {
        if r <= 0.0 || c.a == 0 {
            return;
        }
        let (cx, cy) = (cx - self.ox, cy - self.oy);
        let x0 = ((cx - r - 1.0).floor() as i32).max(0);
        let x1 = ((cx + r + 1.0).ceil() as i32).min(self.w - 1);
        let y0 = ((cy - r - 1.0).floor() as i32).max(0);
        let y1 = ((cy + r + 1.0).ceil() as i32).min(self.h - 1);
        for y in y0..=y1 {
            let dy = y as f64 - cy;
            for x in x0..=x1 {
                let dx = x as f64 - cx;
                let cov = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0) as f32;
                self.blend(x, y, c, cov);
            }
        }
    }

    /// Kapalı çokgeni çift-tek kuralıyla (GDI+ FillMode.Alternate), satır başına 4 alt tarama ile doldurur.
    fn fill_path(&mut self, pts: &[(f64, f64)], c: Rgba) {
        if pts.len() < 3 || c.a == 0 {
            return;
        }
        let pts: Vec<(f64, f64)> = pts.iter().map(|p| (p.0 - self.ox, p.1 - self.oy)).collect();
        let (mut miny, mut maxy, mut minx, mut maxx) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in &pts {
            miny = miny.min(p.1);
            maxy = maxy.max(p.1);
            minx = minx.min(p.0);
            maxx = maxx.max(p.0);
        }
        let y0 = ((miny - 0.5).floor() as i32).max(0);
        let y1 = ((maxy + 0.5).ceil() as i32).min(self.h - 1);
        let x0 = ((minx - 0.5).floor() as i32).max(0);
        let x1 = ((maxx + 0.5).ceil() as i32).min(self.w - 1);
        if y0 > y1 || x0 > x1 {
            return;
        }
        const SUB: i32 = 4;
        let width = (x1 - x0 + 1) as usize;
        let mut cov = vec![0f32; width];
        let mut xs: Vec<f64> = Vec::with_capacity(16);
        for y in y0..=y1 {
            cov.iter_mut().for_each(|v| *v = 0.0);
            for k in 0..SUB {
                let sy = y as f64 - 0.5 + (k as f64 + 0.5) / SUB as f64;
                xs.clear();
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                        xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
                xs.sort_by(|a, b| a.total_cmp(b));
                for pair in xs.as_chunks::<2>().0 {
                    // Piksel x, [x-0.5, x+0.5) aralığını kaplar.
                    let (sa, sb) = (pair[0] + 0.5 - x0 as f64, pair[1] + 0.5 - x0 as f64);
                    let (sa, sb) = (sa.max(0.0), sb.min(width as f64));
                    if sb <= sa {
                        continue;
                    }
                    let (ia, ib) = (sa.floor() as usize, sb.floor() as usize);
                    let w = 1.0 / SUB as f32;
                    if ia == ib {
                        cov[ia] += (sb - sa) as f32 * w;
                        continue;
                    }
                    cov[ia] += (ia as f64 + 1.0 - sa) as f32 * w;
                    for v in cov.iter_mut().take(ib).skip(ia + 1) {
                        *v += w;
                    }
                    if ib < width {
                        cov[ib] += (sb - ib as f64) as f32 * w;
                    }
                }
            }
            for (i, &v) in cov.iter().enumerate() {
                if v > 0.0 {
                    self.blend(x0 + i as i32, y, c, v);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(px: &mut [u32], w: i32, h: i32) -> Canvas<'_> {
        Canvas { px, w, h, ox: 0.0, oy: 0.0 }
    }

    #[test]
    fn hex_and_hsl_match_csharp() {
        assert_eq!(parse_hex("#00ff7f"), Rgb(0, 255, 127));
        assert_eq!(parse_hex("bad"), DEFAULT_COLOR);
        assert_eq!(parse_hex("#zzzzzz"), DEFAULT_COLOR);
        assert_eq!(from_hsl(0.0, 1.0, 0.6), Rgb(255, 51, 51));
        assert_eq!(from_hsl(120.0, 1.0, 0.6), Rgb(51, 255, 51));
    }

    #[test]
    fn circle_and_polygon_fill_premultiplied() {
        let mut px = vec![0u32; 32 * 32];
        let mut c = canvas(&mut px, 32, 32);
        c.fill_circle(16.0, 16.0, 6.0, Rgba::new(255, 255, 0, 0));
        assert_eq!(px[16 * 32 + 16], 0xFFFF0000);
        assert_eq!(px[0], 0);
        // yarı saydam kare: önceden çarpılmış renk = renk × alfa
        let mut px = vec![0u32; 16 * 16];
        let mut c = canvas(&mut px, 16, 16);
        c.fill_path(&[(1.5, 1.5), (10.5, 1.5), (10.5, 10.5), (1.5, 10.5)], Rgba::new(128, 0, 0, 255));
        assert_eq!(px[5 * 16 + 5], 0x80000080);
        assert_eq!(px[12 * 16 + 12], 0);
        // kenar pikseli yarı kaplanır (piksel 1, [0.5,1.5) aralığı; kenar 1.5'te → kaplama 0)
        assert_eq!(px[5 * 16 + 1], 0);
        assert_eq!(px[5 * 16 + 2], 0x80000080);
    }

    #[test]
    fn shapes_are_closed_and_particles_age_out() {
        assert_eq!(star(0.0, 0.0, 5.0, 0.0).len(), 10);
        assert!(sparkle(0.0, 0.0, 5.0, 0.3).len() > 20);
        let h = heart(0.0, 0.0, 5.0);
        assert_eq!(h.first(), h.last());
        let mut rng = Rng::new();
        let mut parts = Vec::new();
        for s in STYLES {
            spawn(&mut parts, &mut rng, s, 14, 10.0, 10.0, 3.0, 4.0);
        }
        assert_eq!(parts.len(), 6); // stars, sparkles, smoke, 2×fire, hearts
        for _ in 0..200 {
            step_parts(&mut parts);
        }
        assert!(parts.is_empty());
    }
}
