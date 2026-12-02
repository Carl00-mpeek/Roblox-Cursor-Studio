//! Simgeler (C# `UI/Icons.cs`): 24×24 SVG yol verileri. egui yalnızca dışbükey çokgen
//! doldurabildiği için yollar burada düzleştirilip alfa maskesine rasterleştirilir ve
//! (ad, piksel boyutu) başına beyaz doku olarak önbelleğe alınır; çizerken renklendirilir.

use std::collections::HashMap;
use std::sync::Mutex;

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions};

const STROKE_W: f32 = 1.9;

fn circle(cx: f32, cy: f32, r: f32) -> String {
    format!("M{},{} a{r},{r} 0 1 0 {},0 a{r},{r} 0 1 0 {},0 z", cx - r, cy, 2.0 * r, -2.0 * r)
}

fn path_data(name: &str) -> Option<String> {
    let s = |x: &str| Some(x.to_string());
    match name {
        "preview" => s("M6,4 h12 a3,3 0 0 1 3,3 v8 a3,3 0 0 1 -3,3 h-12 a3,3 0 0 1 -3,-3 v-8 a3,3 0 0 1 3,-3 z m-3 11 5-4.5 4 3.5 3-2.5 6 5 M8 21h8"),
        "palette" => Some(format!(
            "M12 3.2c-5 0-9 3.7-9 8.3 0 3.1 2.3 5 4.7 5H9a1.7 1.7 0 0 1 1.3 2.8 1.6 1.6 0 0 0 1.2 2.6c5.1 0 9.5-3.4 9.5-8.5C21 6.9 17 3.2 12 3.2z {} {} {}",
            circle(7.5, 11.0, 1.0),
            circle(10.5, 7.5, 1.0),
            circle(15.0, 7.5, 1.0)
        )),
        "restore" => s("M3.5 12a8.5 8.5 0 1 0 2.6-6.1 M3.5 4.5v4.8h4.8"),
        "pack" => s("M21 8 12 3 3 8v8l9 5 9-5z m-18 0 9 5 9-5M12 13v8"),
        "refresh" => s("M20 12a8 8 0 1 1-2.5-5.8 M20 4v5h-5"),
        "font" => s("M5 7V5h14v2 M12 5v14 M9 19h6"),
        "home" => s("M3.5 11.2 12 3.8l8.5 7.4V20a1 1 0 0 1-1 1H15v-6H9v6H4.5a1 1 0 0 1-1-1z"),
        "anim" => s("m5 3 14 8-6 1.8L9.5 19z M15 15.5 20 21"),
        "settings" => Some(format!("M4 7h9M17 7h3M4 17h3M11 17h9 {} {}", circle(15.0, 7.0, 2.0), circle(9.0, 17.0, 2.0))),
        "autofit" => Some(format!("M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5 {}", circle(12.0, 12.0, 2.5))),
        "center" => Some(format!("{} {}", circle(12.0, 12.0, 8.0), circle(12.0, 12.0, 1.5))),
        "cross" => s("M12 3v18M3 12h18"),
        "minimize" => s("M6 12h12"),
        "maximize" => s("M6.5 6.5h11v11h-11z"),
        "close" => s("M6.5 6.5l11 11M17.5 6.5l-11 11"),
        "check" => s("M5 12.5l4.5 4.5L19 7.5"),
        "star" => s("M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z"),
        "tag" => Some(format!("M3.5 12.2V4.5a1 1 0 0 1 1-1h7.7l8.3 8.3a1 1 0 0 1 0 1.4l-7.3 7.3a1 1 0 0 1-1.4 0z {}", circle(8.0, 8.0, 1.3))),
        "link" => s("M10 14a4 4 0 0 0 5.7 0l3.2-3.2a4 4 0 0 0-5.7-5.7L11.6 6.7 M14 10a4 4 0 0 0-5.7 0L5.1 13.2a4 4 0 0 0 5.7 5.7l1.6-1.6"),
        "trash" => s("M4 7h16M9.5 7V4.5h5V7M6.5 7l1 12.5h9l1-12.5M10 11v5M14 11v5"),
        "import" => s("M12 4v11M7.5 10.5 12 15l4.5-4.5M4.5 19.5h15"),
        "export" => s("M12 15V4M7.5 8.5 12 4l4.5 4.5M4.5 19.5h15"),
        "film" => s("M5,4 h14 a1,1 0 0 1 1,1 v14 a1,1 0 0 1 -1,1 h-14 a1,1 0 0 1 -1,-1 v-14 a1,1 0 0 1 1,-1 z M8 4v16M16 4v16M4 9h4M4 15h4M16 9h4M16 15h4"),
        "eye" => Some(format!("M2.5 12s3.5-6.5 9.5-6.5 9.5 6.5 9.5 6.5-3.5 6.5-9.5 6.5S2.5 12 2.5 12z {}", circle(12.0, 12.0, 2.8))),
        "folder" => s("M3.5 7.5a1 1 0 0 1 1-1h5l2 2h8a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-15a1 1 0 0 1-1-1z"),
        "sound" => s("M4.5 9.5h3l4.5-4v13l-4.5-4h-3z M16 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11"),
        "keyboard" => s("M4,6 h16 a1,1 0 0 1 1,1 v10 a1,1 0 0 1 -1,1 h-16 a1,1 0 0 1 -1,-1 v-10 a1,1 0 0 1 1,-1 z M7 10h.01M11 10h.01M15 10h.01M7 14h10"),
        "coffee" => s("M5 9h11v5a5 5 0 0 1-5 5h-1a5 5 0 0 1-5-5z M16 10h1.5a2.5 2.5 0 0 1 0 5H16 M8 3.5v2.5M11 3.5v2.5"),
        "discord" => s(DISCORD),
        _ => None,
    }
}

const DISCORD: &str = "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z";

// ---------------------------------------------------------------- SVG yol ayrıştırıcı

#[derive(Debug, Clone, Default)]
pub struct SubPath {
    pub pts: Vec<(f32, f32)>,
    pub closed: bool,
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip_sep(&mut self) {
        while self.i < self.b.len() && (self.b[self.i].is_ascii_whitespace() || self.b[self.i] == b',') {
            self.i += 1;
        }
    }
    fn peek_cmd(&mut self) -> Option<u8> {
        self.skip_sep();
        let c = *self.b.get(self.i)?;
        c.is_ascii_alphabetic().then_some(c)
    }
    fn has_number(&mut self) -> bool {
        self.skip_sep();
        matches!(self.b.get(self.i), Some(c) if c.is_ascii_digit() || *c == b'-' || *c == b'+' || *c == b'.')
    }
    fn num(&mut self) -> Option<f32> {
        self.skip_sep();
        let start = self.i;
        let b = self.b;
        if matches!(b.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = b.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        if matches!(b.get(self.i), Some(b'e' | b'E')) && matches!(b.get(self.i + 1), Some(c) if c.is_ascii_digit() || *c == b'-' || *c == b'+') {
            self.i += 2;
            while matches!(b.get(self.i), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        std::str::from_utf8(&b[start..self.i]).ok()?.parse().ok()
    }
    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        let c = *self.b.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }
}

fn flatten_cubic(out: &mut Vec<(f32, f32)>, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)) {
    let n = 16;
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0;
        let y = u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1;
        out.push((x, y));
    }
}

#[allow(clippy::too_many_arguments)]
fn flatten_arc(out: &mut Vec<(f32, f32)>, p0: (f32, f32), rx: f32, ry: f32, phi_deg: f32, large: bool, sweep: bool, p1: (f32, f32)) {
    if (p0.0 - p1.0).abs() < 1e-6 && (p0.1 - p1.1).abs() < 1e-6 {
        return;
    }
    let (mut rx, mut ry) = (rx.abs() as f64, ry.abs() as f64);
    if rx < 1e-9 || ry < 1e-9 {
        out.push(p1);
        return;
    }
    let phi = (phi_deg as f64).to_radians();
    let (sp, cp) = phi.sin_cos();
    let (x0, y0, x1, y1) = (p0.0 as f64, p0.1 as f64, p1.0 as f64, p1.1 as f64);
    let dx = (x0 - x1) / 2.0;
    let dy = (y0 - y1) / 2.0;
    let x1p = cp * dx + sp * dy;
    let y1p = -sp * dx + cp * dy;
    let lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lam > 1.0 {
        let s = lam.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den.abs() < 1e-12 { 0.0 } else { (num / den).max(0.0).sqrt() };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cp * cxp - sp * cyp + (x0 + x1) / 2.0;
    let cy = sp * cxp + cp * cyp + (y0 + y1) / 2.0;
    let ang = |ux: f64, uy: f64, vx: f64, vy: f64| {
        
        (ux * vy - uy * vx).atan2(ux * vx + uy * vy)
    };
    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let th1 = ang(1.0, 0.0, ux, uy);
    let mut dth = ang(ux, uy, vx, vy);
    if !sweep && dth > 0.0 {
        dth -= std::f64::consts::TAU;
    } else if sweep && dth < 0.0 {
        dth += std::f64::consts::TAU;
    }
    let n = ((dth.abs() / (std::f64::consts::PI / 16.0)).ceil() as usize).max(2);
    for k in 1..=n {
        let th = th1 + dth * k as f64 / n as f64;
        let (st, ct) = th.sin_cos();
        let x = cp * rx * ct - sp * ry * st + cx;
        let y = sp * rx * ct + cp * ry * st + cy;
        out.push((x as f32, y as f32));
    }
    if let Some(last) = out.last_mut() {
        *last = p1;
    }
}

/// SVG yol verisini (M L H V C S Q A Z ve göreli biçimleri) alt yollara düzleştirir.
pub fn parse_path(d: &str) -> Vec<SubPath> {
    let mut lx = Lexer { b: d.as_bytes(), i: 0 };
    let mut subs: Vec<SubPath> = Vec::new();
    let mut cur = SubPath::default();
    let mut pos = (0.0f32, 0.0f32);
    let mut start = pos;
    let mut last_ctrl: Option<(f32, f32)> = None;
    let mut cmd = b'M';
    let flush = |cur: &mut SubPath, subs: &mut Vec<SubPath>| {
        if cur.pts.len() > 1 {
            subs.push(std::mem::take(cur));
        } else {
            cur.pts.clear();
            cur.closed = false;
        }
    };
    loop {
        if let Some(c) = lx.peek_cmd() {
            lx.i += 1;
            cmd = c;
            if c == b'Z' || c == b'z' {
                cur.closed = true;
                pos = start;
                flush(&mut cur, &mut subs);
                last_ctrl = None;
                continue;
            }
        } else if !lx.has_number() {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { pos } else { (0.0, 0.0) };
        let before = lx.i;
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let (Some(x), Some(y)) = (lx.num(), lx.num()) else { break };
                flush(&mut cur, &mut subs);
                pos = (ox + x, oy + y);
                start = pos;
                cur.pts.push(pos);
                // sonraki çiftler örtük L/l
                cmd = if rel { b'l' } else { b'L' };
                last_ctrl = None;
            }
            b'L' => {
                let (Some(x), Some(y)) = (lx.num(), lx.num()) else { break };
                if cur.pts.is_empty() {
                    cur.pts.push(pos);
                }
                pos = (ox + x, oy + y);
                cur.pts.push(pos);
                last_ctrl = None;
            }
            b'H' => {
                let Some(x) = lx.num() else { break };
                if cur.pts.is_empty() {
                    cur.pts.push(pos);
                }
                pos = (ox + x, pos.1);
                cur.pts.push(pos);
                last_ctrl = None;
            }
            b'V' => {
                let Some(y) = lx.num() else { break };
                if cur.pts.is_empty() {
                    cur.pts.push(pos);
                }
                pos = (pos.0, oy + y);
                cur.pts.push(pos);
                last_ctrl = None;
            }
            b'C' => {
                let v: Option<Vec<f32>> = (0..6).map(|_| lx.num()).collect();
                let Some(v) = v else { break };
                if cur.pts.is_empty() {
                    cur.pts.push(pos);
                }
                let p1 = (ox + v[0], oy + v[1]);
                let p2 = (ox + v[2], oy + v[3]);
                let p3 = (ox + v[4], oy + v[5]);
                flatten_cubic(&mut cur.pts, pos, p1, p2, p3);
                last_ctrl = Some(p2);
                pos = p3;
            }
            b'S' => {
                let v: Option<Vec<f32>> = (0..4).map(|_| lx.num()).collect();
                let Some(v) = v else { break };
                if cur.pts.is_empty() {
                    cur.pts.push(pos);
                }
                let p1 = match last_ctrl {
                    Some(c) => (2.0 * pos.0 - c.0, 2.0 * pos.1 - c.1),
                    None => pos,
                };
                let p2 = (ox + v[0], oy + v[1]);
                let p3 = (ox + v[2], oy + v[3]);
                flatten_cubic(&mut cur.pts, pos, p1, p2, p3);
                last_ctrl = Some(p2);
                pos = p3;
            }
            b'Q' => {
                let v: Option<Vec<f32>> = (0..4).map(|_| lx.num()).collect();
                let Some(v) = v else { break };
                if cur.pts.is_empty() {
                    cur.pts.push(pos);
                }
                let q = (ox + v[0], oy + v[1]);
                let p3 = (ox + v[2], oy + v[3]);
                let c1 = (pos.0 + 2.0 / 3.0 * (q.0 - pos.0), pos.1 + 2.0 / 3.0 * (q.1 - pos.1));
                let c2 = (p3.0 + 2.0 / 3.0 * (q.0 - p3.0), p3.1 + 2.0 / 3.0 * (q.1 - p3.1));
                flatten_cubic(&mut cur.pts, pos, c1, c2, p3);
                last_ctrl = None;
                pos = p3;
            }
            b'A' => {
                let (Some(rx), Some(ry), Some(rot)) = (lx.num(), lx.num(), lx.num()) else { break };
                let (Some(large), Some(sweep)) = (lx.flag(), lx.flag()) else { break };
                let (Some(x), Some(y)) = (lx.num(), lx.num()) else { break };
                if cur.pts.is_empty() {
                    cur.pts.push(pos);
                }
                let p1 = (ox + x, oy + y);
                flatten_arc(&mut cur.pts, pos, rx, ry, rot, large, sweep, p1);
                pos = p1;
                last_ctrl = None;
            }
            _ => break,
        }
        if lx.i == before {
            break;
        }
    }
    flush(&mut cur, &mut subs);
    subs
}

// ---------------------------------------------------------------- rasterleştirme

fn seg_dist2(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (a.0 + t * dx - px, a.1 + t * dy - py);
    cx * cx + cy * cy
}

fn segments(subs: &[SubPath]) -> Vec<((f32, f32), (f32, f32))> {
    let mut v = Vec::new();
    for s in subs {
        for w in s.pts.windows(2) {
            v.push((w[0], w[1]));
        }
        if s.closed {
            if let (Some(&a), Some(&b)) = (s.pts.last(), s.pts.first()) {
                v.push((a, b));
            }
        }
    }
    v
}

/// Alfa maskesi (px×px). `fill`: sıfır olmayan kuralla doldurma; `stroke`: 1.9 birim çizgi.
pub fn rasterize(subs: &[SubPath], px: usize, fill: bool, stroke: bool) -> Vec<u8> {
    let scale = px as f32 / 24.0;
    let mut alpha = vec![0f32; px * px];
    let segs: Vec<_> = segments(subs)
        .into_iter()
        .map(|(a, b)| ((a.0 * scale, a.1 * scale), (b.0 * scale, b.1 * scale)))
        .collect();
    if fill {
        // her kapalı/açık alt yol kapanmış kabul edilir (SVG doldurma kuralı)
        let mut edges: Vec<((f32, f32), (f32, f32))> = Vec::new();
        for s in subs {
            let n = s.pts.len();
            for i in 0..n {
                let a = s.pts[i];
                let b = s.pts[(i + 1) % n];
                edges.push(((a.0 * scale, a.1 * scale), (b.0 * scale, b.1 * scale)));
            }
        }
        const SS: usize = 4;
        for y in 0..px {
            for sy in 0..SS {
                let fy = y as f32 + (sy as f32 + 0.5) / SS as f32;
                let mut xs: Vec<(f32, i32)> = Vec::new();
                for &(a, b) in &edges {
                    if (a.1 <= fy && b.1 > fy) || (b.1 <= fy && a.1 > fy) {
                        let t = (fy - a.1) / (b.1 - a.1);
                        xs.push((a.0 + t * (b.0 - a.0), if b.1 > a.1 { 1 } else { -1 }));
                    }
                }
                xs.sort_by(|p, q| p.0.total_cmp(&q.0));
                for x in 0..px {
                    for sx in 0..SS {
                        let fx = x as f32 + (sx as f32 + 0.5) / SS as f32;
                        let w: i32 = xs.iter().take_while(|e| e.0 < fx).map(|e| e.1).sum();
                        if w != 0 {
                            alpha[y * px + x] += 1.0 / (SS * SS) as f32;
                        }
                    }
                }
            }
        }
    }
    if stroke {
        let hw = STROKE_W * scale / 2.0;
        for y in 0..px {
            for x in 0..px {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut best = f32::MAX;
                for &(a, b) in &segs {
                    best = best.min(seg_dist2(fx, fy, a, b));
                }
                let cov = (hw + 0.5 - best.sqrt()).clamp(0.0, 1.0);
                let i = y * px + x;
                alpha[i] = alpha[i].max(cov);
            }
        }
    }
    alpha.into_iter().map(|a| (a.clamp(0.0, 1.0) * 255.0).round() as u8).collect()
}

// ---------------------------------------------------------------- doku önbelleği

fn cache() -> &'static Mutex<HashMap<(String, usize), Option<TextureHandle>>> {
    type Cache = Mutex<HashMap<(String, usize), Option<TextureHandle>>>;
    static C: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `name` ya da `name:fill`. Bilinmeyen ad için `None`.
pub fn texture(ctx: &egui::Context, name: &str, px: usize) -> Option<TextureHandle> {
    let key = (name.to_string(), px);
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = c.get(&key) {
        return t.clone();
    }
    let (base, filled) = match name.strip_suffix(":fill") {
        Some(b) => (b, true),
        None => (name, false),
    };
    let tex = path_data(base).map(|d| {
        let subs = parse_path(&d);
        let is_discord = base == "discord";
        let a = rasterize(&subs, px, filled || is_discord, !is_discord);
        let rgba: Vec<u8> = a.iter().flat_map(|&v| [255, 255, 255, v]).collect();
        let img = ColorImage::from_rgba_unmultiplied([px, px], &rgba);
        ctx.load_texture(format!("icon-{name}-{px}"), img, TextureOptions::LINEAR)
    });
    c.insert(key, tex.clone());
    tex
}

/// Simgeyi `rect` içine `color` ile çizer.
pub fn paint(ui: &egui::Ui, name: &str, rect: Rect, color: Color32) {
    let ppp = ui.ctx().pixels_per_point();
    let px = (rect.width().max(rect.height()) * ppp).round().max(4.0) as usize;
    if let Some(t) = texture(ui.ctx(), name, px) {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().image(t.id(), rect, uv, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_compact_numbers_and_arcs() {
        let subs = parse_path(DISCORD);
        assert_eq!(subs.len(), 3, "dış şekil + iki göz");
        for s in &subs {
            for &(x, y) in &s.pts {
                assert!((-0.5..=24.5).contains(&x) && (-0.5..=24.5).contains(&y), "nokta taşmış: {x},{y}");
            }
        }
    }

    #[test]
    fn circle_closes_and_relative_moves() {
        let subs = parse_path(&circle(12.0, 12.0, 8.0));
        assert_eq!(subs.len(), 1);
        let (minx, maxx) = subs[0].pts.iter().fold((f32::MAX, f32::MIN), |m, p| (m.0.min(p.0), m.1.max(p.0)));
        assert!((minx - 4.0).abs() < 0.05 && (maxx - 20.0).abs() < 0.05);
        let pack = parse_path(path_data("pack").as_deref().unwrap());
        assert_eq!(pack.len(), 3);
        let eye = parse_path(path_data("eye").as_deref().unwrap());
        assert_eq!(eye.len(), 2);
    }

    #[test]
    fn rasterize_has_coverage() {
        let subs = parse_path(path_data("cross").as_deref().unwrap());
        let a = rasterize(&subs, 24, false, true);
        assert!(a[12 * 24 + 12] > 200);
        assert_eq!(a[0], 0);
        let d = parse_path(DISCORD);
        let f = rasterize(&d, 48, true, false);
        // göz deliği boş, gövde dolu
        assert!(f[(26) * 48 + 16] < 40, "göz deliği dolu");
        assert!(f[(20) * 48 + 24] > 200, "gövde boş");
    }
}
