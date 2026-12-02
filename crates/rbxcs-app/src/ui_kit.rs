//! Ortak arayüz parçaları (C# `UI/Ui.cs` + `Theme.xaml` stilleri): hap düğmeler, paneller,
//! kartlar, anahtar, onay kutusu, çip, satranç zemini, piksel resim ve gradyan katmanları.

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Mesh, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

use crate::icons;
use crate::theme::{self, argb, W};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Ghost,
    Small,
    Primary,
    PrimarySmall,
    Danger,
    Discord,
    Donate,
    Flat,
    Close,
    Nav(bool),
    Tab(bool),
}

impl Btn {
    fn padding(self) -> Vec2 {
        match self {
            Btn::Ghost | Btn::Primary => vec2(14.0, 8.0),
            Btn::Small | Btn::PrimarySmall | Btn::Danger | Btn::Discord | Btn::Donate => vec2(10.0, 5.0),
            Btn::Flat | Btn::Close => vec2(8.0, 4.0),
            Btn::Nav(_) => vec2(18.0, 8.0),
            Btn::Tab(_) => vec2(14.0, 7.0),
        }
    }

    /// (dolgu üst, dolgu alt, kenar)
    fn colors(self) -> (Color32, Color32, Color32) {
        let neutral = (argb(0x24, 0xFF, 0xFF, 0xFF), argb(0x0F, 0xFF, 0xFF, 0xFF), argb(0x38, 0xFF, 0xFF, 0xFF));
        let (at, ab) = theme::accent_fill();
        let accent = (at, ab, theme::accent_border());
        match self {
            Btn::Ghost | Btn::Small => neutral,
            Btn::Tab(false) => neutral,
            Btn::Primary | Btn::PrimarySmall | Btn::Tab(true) | Btn::Nav(true) => accent,
            Btn::Danger => (argb(0x59, 0xF4, 0x3F, 0x5E), argb(0x2E, 0xF4, 0x3F, 0x5E), argb(0x8C, 0xFB, 0x71, 0x85)),
            Btn::Discord => (argb(0x6B, 0x58, 0x65, 0xF2), argb(0x38, 0x58, 0x65, 0xF2), argb(0x8C, 0x72, 0x89, 0xFF)),
            Btn::Donate => (argb(0x70, 0xFF, 0xD6, 0x78), argb(0x42, 0xFF, 0xAA, 0x3C), argb(0xB3, 0xFF, 0xDC, 0x8C)),
            Btn::Flat | Btn::Close | Btn::Nav(false) => (Color32::TRANSPARENT, Color32::TRANSPARENT, Color32::TRANSPARENT),
        }
    }

    fn font_size(self) -> f32 {
        match self {
            Btn::Small | Btn::PrimarySmall | Btn::Danger | Btn::Discord | Btn::Donate => 12.0,
            _ => 13.0,
        }
    }
}

/// Hap düğme. `icon` + `label` (biri boş olabilir); `min_w`: en küçük genişlik.
/// lang.json etiketlerindeki emoji önekini (ör. "📥 ", "👁️ ") atar: WPF bunları Segoe UI Emoji ile
/// çiziyordu, egui yazı tiplerinde karşılığı yok ve butonlar zaten vektör simge kullanıyor.
pub fn strip_icon_prefix(label: &str) -> &str {
    let is_icon = |c: char| (c as u32) >= 0x2190 && !c.is_alphanumeric() || matches!(c, '️' | '‍');
    let rest = label.trim_start_matches(is_icon);
    if rest.len() == label.len() { label } else { rest.trim_start() }
}

pub fn button_ex(ui: &mut Ui, style: Btn, icon: Option<&str>, label: &str, color: Option<Color32>, min_size: Vec2) -> Response {
    let label = strip_icon_prefix(label);
    let pad = style.padding();
    let fsize = style.font_size();
    let fg = color.unwrap_or(theme::TEXT);
    let galley = (!label.is_empty()).then(|| ui.painter().layout_no_wrap(label.to_string(), theme::font(fsize, W::Semi), fg));
    let icon_sz = if icon.is_some() { fsize + 3.0 } else { 0.0 };
    let gap = if icon.is_some() && galley.is_some() { 7.0 } else { 0.0 };
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x);
    let text_h = galley.as_ref().map_or(0.0, |g| g.size().y);
    let content = vec2(icon_sz + gap + text_w, text_h.max(icon_sz));
    let size = (content + pad * 2.0).max(min_size);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
        let (top, bottom, border) = style.colors();
        let r = CornerRadius::same(14);
        let p = ui.painter();
        if top.a() > 0 || bottom.a() > 0 {
            vgradient_rounded(p, rect, 14.0, fade(top), fade(bottom));
        }
        if border.a() > 0 {
            p.rect_stroke(rect, r, Stroke::new(1.0, fade(border)), StrokeKind::Inside);
            // ince iç parlama çizgisi
            let y = rect.top() + 1.5;
            p.line_segment([pos2(rect.left() + 10.0, y), pos2(rect.right() - 10.0, y)], Stroke::new(1.0, fade(argb(0x2E, 0xFF, 0xFF, 0xFF))));
        }
        if enabled && resp.hovered() {
            let hover = match style {
                Btn::Close => Color32::from_rgb(0xE1, 0x1D, 0x48),
                Btn::Flat | Btn::Nav(false) => argb(0x22, 0xFF, 0xFF, 0xFF),
                _ => argb(0x1F, 0xFF, 0xFF, 0xFF),
            };
            p.rect_filled(rect.shrink(if border.a() > 0 { 1.0 } else { 0.0 }), r, hover);
        }
        let mut x = rect.center().x - content.x / 2.0;
        let cy = rect.center().y;
        if let Some(name) = icon {
            let ir = Rect::from_center_size(pos2(x + icon_sz / 2.0, cy), Vec2::splat(icon_sz));
            icons::paint(ui, name, ir, fade(fg));
            x += icon_sz + gap;
        }
        if let Some(g) = galley {
            let pos = pos2(x, cy - g.size().y / 2.0);
            ui.painter().galley(pos, g, fade(fg));
        }
    }
    if ui.is_enabled() {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Vurgulu (aktif) hap zemini — `Btn::Nav(true)` ile aynı görünüm; alt menüdeki kayan
/// gösterge için düğmeden bağımsız çizilir.
pub fn paint_accent_pill(p: &egui::Painter, rect: Rect) {
    let (top, bottom, border) = Btn::Nav(true).colors();
    vgradient_rounded(p, rect, 14.0, top, bottom);
    p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, border), StrokeKind::Inside);
    let y = rect.top() + 1.5;
    p.line_segment([pos2(rect.left() + 10.0, y), pos2(rect.right() - 10.0, y)], Stroke::new(1.0, argb(0x2E, 0xFF, 0xFF, 0xFF)));
}

pub fn button(ui: &mut Ui, style: Btn, label: &str) -> Response {
    button_ex(ui, style, None, label, None, Vec2::ZERO)
}

pub fn icon_button(ui: &mut Ui, style: Btn, icon: &str, label: &str) -> Response {
    button_ex(ui, style, Some(icon), label, None, Vec2::ZERO)
}

/// Yalnızca simgeli düz düğme (kapat, küçült…).
pub fn flat_icon(ui: &mut Ui, icon: &str, tooltip: &str) -> Response {
    button_ex(ui, Btn::Flat, Some(icon), "", None, vec2(32.0, 28.0)).on_hover_text(tooltip)
}

// ---------------------------------------------------------------- gradyanlar

/// Köşeleri yuvarlatılmış dikey gradyan (köşeler yarıçapla kırpılmış dilimlerle yaklaşıklanır).
pub fn vgradient_rounded(p: &egui::Painter, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    let r = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let n = 12usize;
    let mut mesh = Mesh::default();
    let h = rect.height();
    let inset = |y: f32| -> f32 {
        let d = if y < rect.top() + r {
            rect.top() + r - y
        } else if y > rect.bottom() - r {
            y - (rect.bottom() - r)
        } else {
            0.0
        };
        if d <= 0.0 {
            0.0
        } else {
            r - (r * r - d.min(r) * d.min(r)).sqrt()
        }
    };
    let mut ys: Vec<f32> = Vec::new();
    for i in 0..=n {
        ys.push(rect.top() + r * i as f32 / n as f32);
    }
    for i in 0..=n {
        ys.push(rect.bottom() - r + r * i as f32 / n as f32);
    }
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    for y in &ys {
        let t = ((y - rect.top()) / h).clamp(0.0, 1.0);
        let c = lerp_color(top, bottom, t);
        let dx = inset(*y);
        mesh.colored_vertex(pos2(rect.left() + dx, *y), c);
        mesh.colored_vertex(pos2(rect.right() - dx, *y), c);
    }
    for i in 0..(ys.len() as u32 - 1) {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(Shape::mesh(mesh));
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Dikdörtgeni nx×ny ızgarayla örter; köşe renkleri `f(u, v)` (0..1) ile hesaplanır.
pub fn grid_overlay(p: &egui::Painter, rect: Rect, nx: usize, ny: usize, f: impl Fn(f32, f32) -> Color32) {
    let mut mesh = Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let (u, v) = (i as f32 / nx as f32, j as f32 / ny as f32);
            mesh.colored_vertex(pos2(rect.left() + u * rect.width(), rect.top() + v * rect.height()), f(u, v));
        }
    }
    let w = nx as u32 + 1;
    for j in 0..ny as u32 {
        for i in 0..nx as u32 {
            let a = j * w + i;
            mesh.add_triangle(a, a + 1, a + w);
            mesh.add_triangle(a + 1, a + w + 1, a + w);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// Durak listesiyle doğrusal gradyan rengi.
pub fn stops(stops: &[(f32, Color32)], t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let k = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 1.0 };
            return lerp_color(a.1, b.1, k);
        }
    }
    stops.last().map_or(Color32::TRANSPARENT, |s| s.1)
}

// ---------------------------------------------------------------- kaplar

pub fn glass_fill() -> Color32 {
    lerp_color(theme::GLASS.0, theme::GLASS.1, 0.5)
}

/// Cam panel (radius 18).
pub fn panel<R>(ui: &mut Ui, padding: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(glass_fill())
        .stroke(Stroke::new(1.0, theme::LINE))
        .corner_radius(18)
        .inner_margin(padding)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Kart (koyu yarı saydam). `border`: vurgu kenarı.
pub fn card<R>(ui: &mut Ui, padding: f32, radius: u8, border: Option<Color32>, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, border.unwrap_or(theme::LINE)))
        .corner_radius(radius)
        .inner_margin(padding)
        .show(ui, add)
        .inner
}

// ---------------------------------------------------------------- küçük parçalar

pub fn dot(ui: &mut Ui, color: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size.max(14.0)), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color);
    resp
}

/// Anahtar (46×26). Değiştiyse `true`.
pub fn switch(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(46.0, 26.0), Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let p = ui.painter();
    let track = if *on { theme::accent() } else { argb(0x33, 0xFF, 0xFF, 0xFF) };
    let track = lerp_color(argb(0x33, 0xFF, 0xFF, 0xFF), track, if *on { t } else { 1.0 });
    p.rect_filled(rect, 13, track);
    p.rect_stroke(rect, 13, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
    let x = egui::lerp((rect.left() + 13.0)..=(rect.right() - 13.0), t);
    p.circle_filled(pos2(x, rect.center().y), 10.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    changed
}

/// Hedefe üstel yaklaşan değer (CarlUI `tween::to`): her karede kalan farkın bir kısmı
/// kapanır; ilk görülen değer doğrudan hedefte başlar. Hareket sürerken yeniden çizim ister.
pub fn tween(ui: &Ui, id: egui::Id, target: f32, speed: f32) -> f32 {
    let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
    let cur = ui.ctx().data_mut(|d| *d.get_temp_mut_or(id, target));
    let next = if (target - cur).abs() < 0.5 { target } else { cur + (target - cur) * (1.0 - (-speed * dt).exp()) };
    ui.ctx().data_mut(|d| d.insert_temp(id, next));
    if next != target {
        ui.ctx().request_repaint();
    }
    next
}

/// Bölümlü seçim (CarlUI Segments): eşit hücreler, seçili hücrenin altında kayan vurgu hapı.
/// Seçim değiştiyse `true`.
pub fn segments(ui: &mut Ui, id_salt: &str, items: &[&str], selected: &mut usize, width: f32) -> bool {
    let n = items.len().max(1);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let id = egui::Id::unique(("segments", id_salt));
    let p = ui.painter().clone();
    p.rect_filled(rect, 9, argb(0x0F, 0xFF, 0xFF, 0xFF));
    p.rect_stroke(rect, 9, Stroke::new(1.0, argb(0x14, 0xFF, 0xFF, 0xFF)), StrokeKind::Inside);
    let cell_w = (rect.width() - 6.0) / n as f32;
    let cell = |i: usize| Rect::from_min_size(pos2(rect.left() + 3.0 + cell_w * i as f32, rect.top() + 3.0), vec2(cell_w, rect.height() - 6.0));
    let x = tween(ui, id, cell((*selected).min(n - 1)).left(), 15.0);
    let pill = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(cell_w, rect.height() - 6.0));
    p.rect_filled(pill, 7, theme::accent());
    let mut changed = false;
    for (i, label) in items.iter().enumerate() {
        let r = cell(i);
        let resp = ui.interact(r, id.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = i == *selected;
        if resp.hovered() && !on {
            p.rect_filled(r, 7, argb(0x14, 0xFF, 0xFF, 0xFF));
        }
        if resp.clicked() && !on {
            *selected = i;
            changed = true;
        }
        let color = if on { Color32::WHITE } else { argb(0xC0, 0xFF, 0xFF, 0xFF) };
        p.text(r.center(), Align2::CENTER_CENTER, *label, theme::font(13.0, if on { W::Semi } else { W::Regular }), color);
    }
    changed
}

/// Renk örneği (yuvarlak kare); seçiliyse vurgu halkası.
pub fn swatch(ui: &mut Ui, color: Color32, selected: bool, size: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let p = ui.painter();
    let inner = if selected { r.shrink(3.0) } else { r.shrink(1.0) };
    p.rect_filled(inner, 6, color);
    p.rect_stroke(inner, 6, Stroke::new(1.0, argb(0x33, 0xFF, 0xFF, 0xFF)), StrokeKind::Inside);
    if selected {
        p.rect_stroke(r, 8, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
    } else if resp.hovered() {
        p.rect_stroke(r, 8, Stroke::new(1.0, argb(0x80, 0xFF, 0xFF, 0xFF)), StrokeKind::Inside);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Ton çemberi şeridi (ton kaydırıcısının üstünde, hangi derecenin hangi renk olduğunu gösterir).
pub fn hue_strip(ui: &mut Ui, width: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let steps = 36;
    let mut mesh = Mesh::default();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let [cr, cg, cb] = crate::imaging::hsl_to_rgb(t as f64, 0.75, 0.55);
        let c = Color32::from_rgb(cr, cg, cb);
        let x = egui::lerp(r.left()..=r.right(), t);
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x, r.top()), c);
        mesh.colored_vertex(pos2(x, r.bottom()), c);
        if i > 0 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// Onay kutusu (18 px, radius 5) + etiket.
pub fn checkbox(ui: &mut Ui, on: &mut bool, label: impl Into<egui::WidgetText>) -> bool {
    let galley = label.into().into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    let size = vec2(18.0 + 8.0 + galley.size().x, galley.size().y.max(20.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    let p = ui.painter();
    let fade = |c: Color32| if ui.is_enabled() { c } else { c.gamma_multiply(0.45) };
    let bx = Rect::from_min_size(pos2(rect.left(), rect.center().y - 9.0), Vec2::splat(18.0));
    if *on {
        p.rect_filled(bx, 5, fade(theme::accent()));
        p.rect_stroke(bx, 5, Stroke::new(1.0, fade(theme::accent_hi())), StrokeKind::Inside);
        icons::paint(ui, "check", bx.shrink(2.0), fade(Color32::WHITE));
    } else {
        p.rect_filled(bx, 5, argb(0x22, 0, 0, 0));
        p.rect_stroke(bx, 5, Stroke::new(1.0, fade(argb(0x55, 0xFF, 0xFF, 0xFF))), StrokeKind::Inside);
    }
    ui.painter().galley(pos2(bx.right() + 8.0, rect.center().y - galley.size().y / 2.0), galley, fade(theme::TEXT));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    changed
}

/// Akış içinde hap çip.
pub fn chip(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) -> Response {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(255)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| ui.label(theme::text(text, 11.0, W::Semi, fg)))
        .response
}

/// Çipi bir köşeye çizer (akış dışı); dikdörtgenini döndürür.
pub fn paint_chip(ui: &Ui, anchor: Pos2, align: Align2, text: &str, bg: Color32, fg: Color32) -> Rect {
    let g = ui.painter().layout_no_wrap(text.to_string(), theme::font(11.0, W::Semi), fg);
    let size = g.size() + vec2(16.0, 4.0);
    let rect = align.anchor_size(anchor, size);
    ui.painter().rect_filled(rect, 255, bg);
    ui.painter().galley(rect.min + vec2(8.0, 2.0), g, fg);
    rect
}

/// Simgeli çip (animasyon rozeti vb.).
pub fn paint_icon_chip(ui: &Ui, anchor: Pos2, align: Align2, icon: &str, bg: Color32, size: f32) -> Rect {
    let rect = align.anchor_size(anchor, vec2(size + 10.0, size + 6.0));
    ui.painter().rect_filled(rect, 255, bg);
    icons::paint(ui, icon, Rect::from_center_size(rect.center(), Vec2::splat(size)), Color32::WHITE);
    rect
}

/// Satranç zemini (saydamlığı göstermek için).
pub fn checker(p: &egui::Painter, rect: Rect, cell: f32, radius: u8) {
    let dark = Color32::from_rgb(0x1c, 0x1f, 0x29);
    let light = Color32::from_rgb(0x2a, 0x2f, 0x3d);
    p.rect_filled(rect, radius, dark);
    let clip = p.with_clip_rect(rect.shrink(if radius > 0 { 1.0 } else { 0.0 }).intersect(p.clip_rect()));
    let mut y = rect.top();
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.left() + if row % 2 == 0 { 0.0 } else { cell };
        while x < rect.right() {
            let r = Rect::from_min_size(pos2(x, y), Vec2::splat(cell)).intersect(rect);
            clip.rect_filled(r, 0, light);
            x += cell * 2.0;
        }
        y += cell;
        row += 1;
    }
}

/// Dokuyu `rect` içine oranı koruyarak sığdırır (`max`: en büyük çizim boyutu).
pub fn paint_fit(p: &egui::Painter, tex: egui::TextureId, tex_size: Vec2, rect: Rect, max: Vec2) {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 {
        return;
    }
    let box_ = max.min(rect.size());
    let s = (box_.x / tex_size.x).min(box_.y / tex_size.y);
    let r = Rect::from_center_size(rect.center(), tex_size * s);
    p.image(tex, r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
}

/// Dokuyu `rect`'i tamamen kaplayacak şekilde (UniformToFill) çizer.
pub fn paint_fill(p: &egui::Painter, tex: egui::TextureId, tex_size: Vec2, rect: Rect, radius: u8) {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 {
        return;
    }
    let s = (rect.width() / tex_size.x).max(rect.height() / tex_size.y);
    let shown = rect.size() / (tex_size * s);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), shown);
    if radius == 0 {
        p.image(tex, rect, uv, Color32::WHITE);
    } else {
        p.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(tex, uv));
    }
}

/// Ayar satırı (C# `Ui.SettingsRow`): solda başlık + açıklama, sağda dikey ortalı kontrol;
/// altında 1 px çizgi, dikey 14 px boşluk.
pub fn settings_row(ui: &mut Ui, title: &str, desc: &str, control: impl FnOnce(&mut Ui)) {
    row_impl(ui, title, desc, control, None);
}

/// Ayar satırı + altında ek içerik (`body`, 12 px aralıkla).
pub fn settings_block(ui: &mut Ui, title: &str, desc: &str, control: impl FnOnce(&mut Ui), body: impl FnOnce(&mut Ui)) {
    let mut body = Some(body);
    let mut f = |ui: &mut Ui| {
        if let Some(b) = body.take() {
            b(ui)
        }
    };
    row_impl(ui, title, desc, control, Some(&mut f));
}

fn row_impl(ui: &mut Ui, title: &str, desc: &str, control: impl FnOnce(&mut Ui), body: Option<&mut dyn FnMut(&mut Ui)>) {
    ui.add_space(14.0);
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.set_width(w);
        control(ui);
        ui.add_space(16.0);
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(theme::text(title, 14.0, W::Semi, theme::TEXT));
            if !desc.is_empty() {
                ui.add(egui::Label::new(theme::muted(desc, 12.0)).wrap());
            }
        });
    });
    if let Some(body) = body {
        ui.add_space(12.0);
        body(ui);
    }
    ui.add_space(14.0 - ui.spacing().item_spacing.y.min(14.0));
    let y = ui.cursor().top() - ui.spacing().item_spacing.y / 2.0;
    let r = ui.max_rect();
    ui.painter().hline(r.left()..=r.right(), y, Stroke::new(1.0, theme::LINE));
}

/// Tek satır, taşan metni "…" ile kısaltan etiket.
pub fn label_trunc(ui: &mut Ui, text: RichText) -> Response {
    ui.add(egui::Label::new(text).truncate())
}

/// Üst bilgi satırı: solda başlık(lar), sağda eylemler.
pub fn header_row(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            right(ui);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), left);
        });
    });
}

/// Kaydırıcı (değer gösterimi olmadan).
pub fn slider(ui: &mut Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64, width: f32) -> Response {
    ui.spacing_mut().slider_width = width;
    ui.add(egui::Slider::new(value, range).step_by(step).show_value(false))
}

pub fn input(ui: &mut Ui, text: &mut String, width: f32, hint: &str) -> Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(width)
            .hint_text(theme::muted(hint, 13.0))
            .margin(egui::Margin::symmetric(8, 6)),
    )
}

pub fn grid_columns(avail: f32, min_w: f32, max_cols: usize) -> usize {
    ((avail / min_w).floor() as usize).clamp(1, max_cols)
}

/// Eşit genişlikte sütunlara bölünmüş satırlar halinde öğe yerleştirir.
pub fn uniform_grid<T>(ui: &mut Ui, items: &[T], cols: usize, gap: f32, mut cell: impl FnMut(&mut Ui, usize, &T)) {
    let cols = cols.max(1);
    let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    for (row_i, row) in items.chunks(cols).enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (j, item) in row.iter().enumerate() {
                ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(w);
                    cell(ui, row_i * cols + j, item);
                });
            }
        });
        ui.add_space(gap);
    }
}

#[cfg(test)]
mod tests {
    use super::strip_icon_prefix;

    #[test]
    fn strips_emoji_prefixes_only() {
        assert_eq!(strip_icon_prefix("📥 Import"), "Import");
        assert_eq!(strip_icon_prefix("👁️ Preview (6s)"), "Preview (6s)");
        assert_eq!(strip_icon_prefix("★ Favoriler"), "Favoriler");
        assert_eq!(strip_icon_prefix("+ New Pack"), "+ New Pack");
        assert_eq!(strip_icon_prefix("Çıkış"), "Çıkış");
    }
}
