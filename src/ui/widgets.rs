use eframe::egui::{
    self, pos2, vec2, Color32, Context, CursorIcon, FontFamily, FontId, Id, Mesh, Painter, Rect,
    Sense, Stroke, Ui,
};

use crate::scrollfx::{text_h, Canvas, Xf};
use crate::theme::{self, Theme, ON_ACCENT, TEXT};

pub const CLICK: Sense = Sense {
    click: true,
    drag: false,
    focusable: false,
};

pub const HOVER: Sense = Sense {
    click: false,
    drag: false,
    focusable: false,
};

pub struct Hit {
    pub hovered: bool,
    pub clicked: bool,
    pub pressed: bool,
    pub response: Option<egui::Response>,
}

impl Hit {
    pub fn none() -> Self {
        Self {
            hovered: false,
            clicked: false,
            pressed: false,
            response: None,
        }
    }
}

pub fn hit(
    ui: &mut Ui,
    ctx: &Context,
    cv: &Canvas,
    clip: Rect,
    r: Rect,
    id: Id,
    click: bool,
) -> Hit {
    let area = cv.xf.rect(r).intersect(clip);
    if !area.is_positive() || cv.xf.alpha < 0.05 {
        return Hit::none();
    }
    let sense = if click { CLICK } else { HOVER };
    let resp = ui.interact(area, id, sense);
    if click && resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    Hit {
        hovered: resp.contains_pointer(),
        clicked: click && resp.clicked(),
        pressed: click && resp.is_pointer_button_down_on(),
        response: Some(resp),
    }
}

pub fn faded<'a>(cv: &Canvas<'a>, k: f32) -> Canvas<'a> {
    Canvas {
        p: cv.p,
        xf: Xf {
            alpha: cv.xf.alpha * k,
            ..cv.xf
        },
    }
}

pub struct Btn<'a> {
    pub id: Id,
    pub rect: Rect,
    pub label: &'a str,
    pub size: f32,
    pub primary: bool,
    pub enabled: bool,
}

pub fn button(ui: &mut Ui, ctx: &Context, cv: &Canvas, clip: Rect, b: Btn, th: &Theme) -> bool {
    let h = if b.enabled {
        hit(ui, ctx, cv, clip, b.rect, b.id, true)
    } else {
        Hit::none()
    };
    let t = ctx.animate_bool_with_time(b.id.with("h"), h.hovered, 0.1);
    let r = b.rect;
    let base = if !b.enabled {
        0.4
    } else if h.pressed {
        0.75
    } else {
        1.0
    };
    if b.primary {
        let c = faded(cv, base * (1.0 - 0.12 * t));
        c.fill(r, 12.0, th.accent);
        c.text_c(r.center(), b.label, b.size, true, ON_ACCENT);
    } else {
        let c = faded(cv, base);
        c.fill(
            r,
            12.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, (8.0 + 12.0 * t) as u8),
        );
        c.stroke(
            r,
            12.0,
            1.0,
            theme::mix(
                Color32::from_rgba_unmultiplied(255, 255, 255, 0x1A),
                th.accent,
                t,
            ),
        );
        c.text_c(r.center(), b.label, b.size, true, TEXT);
    }
    h.clicked
}

pub fn button_size(p: &Painter, label: &str, size: f32, pad: egui::Vec2) -> egui::Vec2 {
    let g = p.layout_no_wrap(label.to_string(), crate::scrollfx::font(size, true), TEXT);
    g.size() + pad * 2.0
}

thread_local! {
    static CARDS: std::cell::RefCell<Vec<([f32; 4], f32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn take_cards() -> Vec<([f32; 4], f32)> {
    CARDS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

pub fn card(cv: &Canvas, r: Rect, th: &Theme, hover: bool) {
    let shown = cv.xf.rect(r).intersect(cv.p.clip_rect());
    if shown.is_positive() {
        CARDS.with(|c| {
            c.borrow_mut().push((
                [shown.min.x, shown.min.y, shown.max.x, shown.max.y],
                cv.xf.alpha,
            ))
        });
    }
    cv.fill(r, th.radius, th.card);
    if hover {
        cv.stroke(r, th.radius, 1.0, th.accent);
    }
}

pub fn toggle(cv: &Canvas, c: egui::Pos2, t: f32, accent: Color32, hover: bool) {
    let r = Rect::from_center_size(c, vec2(40.0, 20.0));
    let off_fill = Color32::from_rgba_unmultiplied(0, 0, 0, if hover { 40 } else { 26 });
    cv.fill(r, 10.0, theme::mix(off_fill, accent, t));
    if t < 1.0 {
        cv.stroke(
            r.shrink(0.5),
            9.5,
            1.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, (158.0 * (1.0 - t)) as u8),
        );
    }
    let kx = egui::lerp((r.left() + 10.0)..=(r.right() - 10.0), t);
    let kr = if hover { 7.0 } else { 6.0 };
    let knob = theme::mix(
        Color32::from_rgba_unmultiplied(255, 255, 255, 200),
        Color32::from_rgb(0, 0, 0),
        t,
    );
    cv.circle(pos2(kx, c.y), kr, knob);
}

pub fn checkbox(cv: &Canvas, b: Rect, t: f32, accent: Color32, hover: bool) {
    let off_fill = Color32::from_rgba_unmultiplied(0, 0, 0, if hover { 40 } else { 26 });
    cv.fill(b, 4.0, theme::mix(off_fill, accent, t));
    if t < 1.0 {
        cv.stroke(
            b.shrink(0.5),
            3.5,
            1.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, (158.0 * (1.0 - t)) as u8),
        );
    }
    if t > 0.5 {
        let d = Color32::from_rgb(0, 0, 0);
        let c = b.center();
        cv.line(c + vec2(-4.5, 0.5), c + vec2(-1.5, 3.5), 1.6, d);
        cv.line(c + vec2(-1.5, 3.5), c + vec2(4.5, -3.0), 1.6, d);
    }
}

pub fn spinner(cv: &Canvas, c: egui::Pos2, radius: f32, time: f64, col: Color32) {
    let start = (time * 5.0) as f32;
    let sweep = 4.0 + (time * 2.0).sin() as f32 * 0.8;
    let n = 24;
    for i in 0..n {
        let a0 = start + sweep * i as f32 / n as f32;
        let a1 = start + sweep * (i + 1) as f32 / n as f32;
        cv.line(
            c + vec2(a0.cos(), a0.sin()) * radius,
            c + vec2(a1.cos(), a1.sin()) * radius,
            2.0,
            col,
        );
    }
}

pub fn log_box(p: &Painter, r: Rect, lines: &[String]) {
    p.rect_filled(r, 4.0, Color32::from_rgba_unmultiplied(255, 255, 255, 10));
    p.rect_stroke(r, 4.0, Stroke::new(1.0_f32, theme::border()));
    let inner = r.shrink2(vec2(10.0, 8.0));
    let clip = p.with_clip_rect(inner);
    let f = FontId::new(12.0, FontFamily::Monospace);
    let mut y = inner.max.y;
    for line in lines.iter().rev() {
        let g = clip.layout(line.clone(), f.clone(), TEXT, inner.width());
        y -= g.size().y;
        clip.galley(pos2(inner.min.x, y), g, TEXT);
        if y < inner.min.y {
            break;
        }
    }
}

pub fn banner(p: &Painter, r: Rect, text: &str) {
    p.rect_filled(r, 6.0, Color32::from_rgb(0x43, 0x35, 0x19));
    p.rect_stroke(
        r,
        6.0,
        Stroke::new(1.0_f32, Color32::from_rgb(0x5C, 0x4A, 0x1C)),
    );
    p.text(
        pos2(r.min.x + 12.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        crate::scrollfx::font(14.0, false),
        theme::WARN,
    );
}

pub fn banner_h(p: &Painter) -> f32 {
    text_h(p, "Ag", 14.0, false, f32::INFINITY) + 20.0
}

pub fn gradient(m: &mut Mesh, r: Rect, top: Color32, bottom: Color32) {
    let i = m.vertices.len() as u32;
    m.colored_vertex(r.left_top(), top);
    m.colored_vertex(r.right_top(), top);
    m.colored_vertex(r.right_bottom(), bottom);
    m.colored_vertex(r.left_bottom(), bottom);
    m.add_triangle(i, i + 1, i + 2);
    m.add_triangle(i, i + 2, i + 3);
}

pub fn focus_ring(cv: &Canvas, r: Rect, radius: f32, accent: Color32) {
    cv.stroke(r.expand(3.0), radius + 3.0, 1.5, accent);
}

/// Filter chips share the search bar's box: 36px tall, 8px corners, 14px text inset.
pub const CHIP_H: f32 = 36.0;
pub const CHIP_R: f32 = 8.0;

pub fn chip_size(p: &Painter, label: &str) -> egui::Vec2 {
    let g = p.layout_no_wrap(label.to_string(), crate::scrollfx::font(14.0, false), TEXT);
    vec2(g.size().x + 18.0, CHIP_H)
}

#[allow(clippy::too_many_arguments)]
pub fn chip(
    ui: &mut Ui,
    ctx: &Context,
    cv: &Canvas,
    clip: Rect,
    r: Rect,
    id: Id,
    label: &str,
    on: bool,
    th: &Theme,
) -> bool {
    let h = hit(ui, ctx, cv, clip, r, id, true);
    let t = ctx.animate_bool_with_time(id.with("h"), h.hovered, 0.1);
    let s = ctx.animate_bool_with_time(id.with("on"), on, 0.18);
    // Plain text: muted, brighter on hover, white with an accent underline when selected.
    let col = theme::mix(theme::mix(theme::MUTED, TEXT, t), Color32::WHITE, s);
    cv.text_c(r.center(), label, 14.0, false, col);
    if s > 0.01 {
        let g = cv.p.layout_no_wrap(label.to_string(), crate::scrollfx::font(14.0, false), TEXT);
        let w = g.size().x * s;
        let y = r.center().y + g.size().y / 2.0 + 3.0;
        cv.fill(
            Rect::from_min_size(pos2(r.center().x - w / 2.0, y), vec2(w, 2.0)),
            1.0,
            th.accent,
        );
    }
    h.clicked
}

pub fn badge_w(p: &Painter, label: &str) -> f32 {
    p.layout_no_wrap(label.to_string(), crate::scrollfx::font(11.0, true), TEXT)
        .size()
        .x
        + 16.0
}

pub fn badge(cv: &Canvas, at: egui::Pos2, label: &str, col: Color32) -> f32 {
    let w = badge_w(cv.p, label);
    let r = Rect::from_min_size(at, vec2(w, 18.0));
    cv.fill(r, 9.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12));
    cv.stroke(
        r,
        9.0,
        1.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 20),
    );
    cv.text_c(r.center(), label, 11.0, true, col);
    w
}

pub fn progress(cv: &Canvas, r: Rect, frac: Option<f32>, time: f64, col: Color32) {
    cv.fill(
        r,
        r.height() / 2.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 18),
    );
    match frac {
        Some(f) => {
            let w = r.width() * f.clamp(0.0, 1.0);
            if w > 0.5 {
                cv.fill(
                    Rect::from_min_size(r.min, vec2(w.max(r.height()), r.height())),
                    r.height() / 2.0,
                    col,
                );
            }
        }
        None => {
            let seg = r.width() * 0.3;
            let t = ((time * 0.8).fract() as f32) * (r.width() + seg) - seg;
            let x0 = (r.min.x + t).max(r.min.x);
            let x1 = (r.min.x + t + seg).min(r.max.x);
            if x1 > x0 {
                cv.fill(
                    Rect::from_min_max(pos2(x0, r.min.y), pos2(x1, r.max.y)),
                    r.height() / 2.0,
                    col,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn text_link(
    ui: &mut Ui,
    ctx: &Context,
    cv: &Canvas,
    clip: Rect,
    right_edge: egui::Pos2,
    id: Id,
    label: &str,
    size: f32,
    col: Color32,
) -> (f32, bool) {
    let g =
        cv.p.layout_no_wrap(label.to_string(), crate::scrollfx::font(size, false), col);
    let s = g.size();
    let r = Rect::from_min_size(pos2(right_edge.x - s.x, right_edge.y - s.y / 2.0), s);
    let h = hit(ui, ctx, cv, clip, r.expand(4.0), id, true);
    let c = if h.hovered { Color32::WHITE } else { col };
    cv.text(
        r.min,
        egui::Align::Min,
        label,
        size,
        false,
        c,
        f32::INFINITY,
    );
    (s.x, h.clicked)
}

pub fn action_bar(cv: &Canvas, r: Rect) {
    cv.fill(r, 12.0, Color32::from_rgba_unmultiplied(12, 15, 21, 235));
    cv.stroke(
        r,
        12.0,
        1.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 0x1A),
    );
}
