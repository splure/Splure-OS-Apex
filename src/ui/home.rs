//! The Home page hero and live meter, after the splure.cc homepage.

use eframe::egui::{
    self, pos2, vec2, Align, Color32, Context, Id, LayerId, Mesh, Painter, Pos2, Rect, Shape, Stroke, Ui,
};

use super::widgets::{button, button_size, card, spinner, Btn};
use super::{ApexApp, Page};
use crate::scrollfx::{bezier, fade_up, measure, text_h, Canvas};
use crate::theme::{self, Theme, MUTED, TEXT};
use crate::vitals::{KEEP, STEP};

const TITLE: &str = "This PC";
const BTN_PAD: egui::Vec2 = egui::Vec2 { x: 22.0, y: 13.0 };
pub(super) const METER_H: f32 = 320.0;
const READ_W: f32 = 250.0;

fn title_size(width: f32) -> f32 {
    (width * 0.11).clamp(56.0, 92.0)
}

pub(super) fn hero_h(p: &Painter, width: f32) -> f32 {
    let size = title_size(width);
    text_h(p, TITLE, size, true, width) + 6.0 + text_h(p, "Ag", 16.0, false, width) + 22.0 + 44.0
}

/// The closest point to `p` inside the rounded rectangle.
#[allow(dead_code)]
fn into_rounded(p: Pos2, r: Rect, radius: f32) -> Pos2 {
    let core = r.shrink(radius);
    let q = p.clamp(core.min, core.max);
    let d = p - q;
    if d.length() > radius {
        q + d.normalized() * radius
    } else {
        p
    }
}

/// The outline of a rounded rectangle, split into short pieces.
#[allow(dead_code)]
fn rounded_outline(r: Rect, radius: f32) -> Vec<Pos2> {
    use std::f32::consts::FRAC_PI_2;
    let core = r.shrink(radius);
    // Corner centers, clockwise from top right, with the angle each arc starts at.
    let corners = [
        (core.right_top(), -FRAC_PI_2),
        (core.right_bottom(), 0.0),
        (core.left_bottom(), FRAC_PI_2),
        (core.left_top(), 2.0 * FRAC_PI_2),
    ];
    let arc = |c: Pos2, a: f32| c + vec2(a.cos(), a.sin()) * radius;
    let mut pts = Vec::new();
    for (i, &(c, start)) in corners.iter().enumerate() {
        for k in 0..=8 {
            pts.push(arc(c, start + FRAC_PI_2 * k as f32 / 8.0));
        }
        // The straight edge to the next corner.
        let (next, next_start) = corners[(i + 1) % 4];
        let (a, b) = (arc(c, start + FRAC_PI_2), arc(next, next_start));
        let n = ((b - a).length() / 12.0).ceil().max(1.0) as usize;
        for k in 1..n {
            pts.push(a + (b - a) * (k as f32 / n as f32));
        }
    }
    pts.push(pts[0]);
    pts
}

/// A soft light that follows the cursor across a card and brightens the nearby edge.
pub(super) fn spotlight(_cv: &Canvas, _r: Rect, _radius: f32, _accent: Color32) {}

/// Radial falloff from `col` at the center to nothing at `radius`.
/// Many rings on a bell curve, so neither the rim nor any ring shows as an edge.
/// `fit` moves each point inside the shape being lit.
fn glow_mesh(c: Pos2, radius: f32, col: Color32, fit: impl Fn(Pos2) -> Pos2) -> Mesh {
    const N: u32 = 72;
    const RINGS: u32 = 24;
    // Gaussian shifted to reach exactly zero, with next to no slope, at the rim.
    let edge = (-4.5_f32).exp();
    let mut m = Mesh::default();
    let mut vertex = |p: Pos2| {
        let p = fit(p);
        let r = ((p - c).length() / radius).min(1.0);
        let k = ((-4.5 * r * r).exp() - edge) / (1.0 - edge);
        m.colored_vertex(p, col.gamma_multiply(k.max(0.0)));
    };
    vertex(c);
    for ring in 1..=RINGS {
        let r = ring as f32 / RINGS as f32;
        for i in 0..N {
            let a = i as f32 / N as f32 * std::f32::consts::TAU;
            vertex(c + vec2(a.cos(), a.sin()) * radius * r);
        }
    }
    for i in 0..N {
        let j = (i + 1) % N;
        m.add_triangle(0, 1 + i, 1 + j);
        for ring in 0..RINGS - 1 {
            let (inner, outer) = (1 + ring * N, 1 + (ring + 1) * N);
            m.add_triangle(inner + i, outer + i, outer + j);
            m.add_triangle(inner + i, outer + j, inner + j);
        }
    }
    m
}

fn uptime_text(s: u64) -> String {
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

impl ApexApp {
    fn tuned(&self) -> (usize, usize) {
        [Page::Tweaks, Page::Debloat, Page::Customize]
            .iter()
            .map(|p| self.category_counts(*p))
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_dash(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
        time: f64,
    ) {
        let w = rs.width();
        let fx_t = self.fx_t(time);
        let size = title_size(w);

        // A glow behind the headline that leans toward the cursor.
        let title = measure(cv.p, TITLE, size, true, w);
        if !self.reduced {
            let mouse = ctx.input(|i| i.pointer.hover_pos());
            let home = cv.xf.pt(rs.min + vec2(title.x * 0.5, title.y * 0.6));
            let toward = home;
            let _ = mouse;
            let at = ctx.animate_value_with_time(id.with("gx"), toward.x - home.x, 0.35);
            let ay = ctx.animate_value_with_time(id.with("gy"), toward.y - home.y, 0.35);
            // Painted under the sidebar and title bar, so no panel edge cuts it off.
            // The headline glow was removed; the slot stays empty.
            if let (Some(slot), true) = (self.glow_slot, false) {
                let col = cv
                    .xf
                    .col(theme::with_alpha(th.accent, 16))
                    .gamma_multiply((fx_t / 1.5).min(1.0));
                let center = home + vec2(at, ay);
                let mesh = glow_mesh(center, title.x.max(300.0) * 1.25, col, |p| p);
                ctx.layer_painter(LayerId::background())
                    .set(slot, Shape::mesh(mesh));
            }
        }
        cv.text_rise(rs.min, TITLE, size, true, w, self.rise(fx_t));

        let lead = Canvas {
            p: cv.p,
            xf: cv.xf.then(fade_up(fx_t, 0.5)),
        };
        let btns = Canvas {
            p: cv.p,
            xf: cv.xf.then(fade_up(fx_t, 0.65)),
        };
        let sub = if self.home_status.is_empty() {
            [
                self.win_version.as_str(),
                self.vitals.cpu_name.as_str(),
                self.vitals.gpu_name.as_str(),
            ]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("  ·  ")
        } else {
            format!("{}  ·  {}", self.win_version, self.home_status)
        };
        // Shrinks to fit narrow windows.
        let full = measure(cv.p, &sub, 16.0, false, f32::INFINITY).x;
        let sub_size = (16.0 * w / full.max(1.0)).clamp(12.0, 16.0);
        let sub_y = rs.min.y + title.y + 6.0;
        let sub_h = text_h(cv.p, "Ag", 16.0, false, w);
        let clip = cv.p.with_clip_rect(
            lead.xf
                .rect(Rect::from_min_size(
                    pos2(rs.min.x, sub_y),
                    vec2(w, sub_h + 2.0),
                ))
                .intersect(cv.p.clip_rect()),
        );
        Canvas {
            p: &clip,
            xf: lead.xf,
        }
        .text(
            pos2(rs.min.x, sub_y),
            Align::Min,
            &sub,
            sub_size,
            false,
            MUTED,
            f32::INFINITY,
        );

        let rec = self.recommended_off().len();
        let l1 = format!("Apply recommended ({rec})");
        let l2 = "Create restore point";
        let s1 = button_size(cv.p, &l1, 15.0, BTN_PAD);
        let s2 = button_size(cv.p, l2, 15.0, BTN_PAD);
        let b1 = Rect::from_min_size(pos2(rs.min.x, rs.max.y - s1.y), s1);
        let b2 = Rect::from_min_size(pos2(b1.max.x + 10.0, b1.min.y), s2);
        let apply = Btn {
            id: id.with(2),
            rect: b1,
            label: &l1,
            size: 15.0,
            primary: true,
            enabled: rec > 0 && !self.batch_busy,
        };
        if button(ui, ctx, &btns, list, apply, th) {
            let ids = self.recommended_off();
            self.apply_set("Recommended tweaks", ids);
        }
        let restore = Btn {
            id: id.with(1),
            rect: b2,
            label: l2,
            size: 15.0,
            primary: false,
            enabled: !self.maint.busy[2],
        };
        if button(ui, ctx, &btns, list, restore, th) {
            self.maintenance(2, false);
            self.home_status = "Creating restore point...".into();
        }
        if self.maint.busy[2] {
            spinner(
                cv,
                pos2(b2.max.x + 18.0, b2.center().y),
                7.0,
                time,
                th.accent_text,
            );
        }
    }

    /// The big number, the live CPU trace and the per-core bars.
    pub(super) fn paint_meter(&mut self, th: &Theme, cv: &Canvas, rs: Rect, time: f64) {
        card(cv, rs, th, false);

        let (on, total) = self.tuned();
        let target = on as f32 / total.max(1) as f32;
        let fx_t = self.fx_t(time);
        // Counts up as the page opens, and glides when tweaks change.
        if self.reduced {
            self.tuned_shown = target;
        } else if fx_t > 0.9 {
            let dt = cv.p.ctx().input(|i| i.stable_dt.min(0.05));
            self.tuned_shown += (target - self.tuned_shown) * (1.0 - (-dt * 3.2).exp());
        }
        let shown = self.tuned_shown;
        // White on stock Windows, accent once tuned, like the site's meter.
        let hot = theme::mix(Color32::from_rgb(0xF2, 0xF2, 0xF2), th.accent, shown);

        if !self.reduced {
            spotlight(cv, rs, th.radius, th.accent);
        }

        let split = rs.min.x + READ_W;
        let hair = theme::border();
        cv.line(pos2(split, rs.min.y), pos2(split, rs.max.y), 1.0, hair);

        // Left: how tuned this PC is.
        let x = rs.min.x + 24.0;
        let num = format!("{}", (shown * 100.0).round() as u32);
        let ns = cv.text(
            pos2(x - 3.0, rs.min.y + 14.0),
            Align::Min,
            &num,
            104.0,
            true,
            Color32::WHITE,
            f32::INFINITY,
        );
        cv.text(
            pos2(x + ns.x + 2.0, rs.min.y + 14.0 + ns.y * 0.58),
            Align::Min,
            "%",
            26.0,
            true,
            MUTED,
            f32::INFINITY,
        );
        let mut y = rs.min.y + 14.0 + ns.y - 4.0;
        let cap = cv.text(
            pos2(x, y),
            Align::Min,
            &format!("tuned · {on} of {total} tweaks"),
            13.0,
            false,
            MUTED,
            READ_W,
        );
        y += cap.y + 12.0;
        let bar = Rect::from_min_size(pos2(x, y), vec2(READ_W - 48.0, 4.0));
        cv.fill(bar, 2.0, Color32::from_white_alpha(22));
        if shown > 0.001 {
            let f = Rect::from_min_size(bar.min, vec2(bar.width() * shown, bar.height()));
            cv.fill(f.expand(3.0), 5.0, theme::with_alpha(hot, 28));
            cv.fill(f, 2.0, hot);
        }

        // Readouts, two by two.
        let v = &self.vitals;
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        let readouts = [
            ("Memory", format!("{:.1} GB", gb(v.mem_used))),
            ("Installed", format!("{:.0} GB", gb(v.mem_total))),
            ("Processes", v.processes.to_string()),
            ("Uptime", uptime_text(v.uptime_s)),
        ];
        let cw = (READ_W - 48.0 - 14.0) / 2.0;
        for (i, (name, value)) in readouts.iter().enumerate() {
            let at = pos2(
                x + (i % 2) as f32 * (cw + 14.0),
                rs.max.y - 106.0 + (i / 2) as f32 * 47.0,
            );
            cv.line(at, at + vec2(cw, 0.0), 1.0, hair);
            cv.text(at + vec2(0.0, 6.0), Align::Min, name, 12.0, false, MUTED, cw);
            cv.text(at + vec2(0.0, 21.0), Align::Min, value, 16.0, true, TEXT, cw);
        }

        // Right: live processor load.
        let g = Rect::from_min_max(pos2(split, rs.min.y), rs.max);
        cv.text(
            g.min + vec2(22.0, 18.0),
            Align::Min,
            "Processor load",
            13.0,
            true,
            th.accent_text,
            g.width(),
        );
        let live = format!("{}%", (v.cpu() * 100.0).round() as u32);
        let ls = measure(cv.p, &live, 28.0, true, f32::INFINITY);
        cv.text(
            pos2(g.max.x - 22.0 - ls.x, g.min.y + 10.0),
            Align::Min,
            &live,
            28.0,
            true,
            TEXT,
            f32::INFINITY,
        );

        let cores_h = 44.0;
        let plot = Rect::from_min_max(
            g.min + vec2(1.0, 56.0),
            g.max - vec2(0.0, cores_h + 30.0),
        );
        self.paint_trace(cv, plot, hot, time);

        // Per-core bars.
        let n = v.cores.len();
        if n > 0 {
            let area = Rect::from_min_max(
                pos2(g.min.x + 22.0, g.max.y - 16.0 - cores_h),
                pos2(g.max.x - 22.0, g.max.y - 16.0),
            );
            let gap = if n > 32 { 1.0 } else { 3.0 };
            let bw = (area.width() - gap * (n - 1) as f32) / n as f32;
            for (i, &load) in v.cores.iter().enumerate() {
                let l = if self.reduced {
                    load
                } else {
                    cv.p.ctx()
                        .animate_value_with_time(Id::new(("core", i)), load, STEP as f32)
                };
                let x = area.min.x + i as f32 * (bw + gap);
                let slot = Rect::from_min_max(pos2(x, area.min.y), pos2(x + bw, area.max.y));
                cv.fill(slot, 2.0, Color32::from_white_alpha(10));
                let h = (l * area.height()).max(2.0);
                let fill = Rect::from_min_max(pos2(x, area.max.y - h), slot.max);
                cv.fill(fill, 2.0, hot.gamma_multiply(0.35 + 0.65 * l));
            }
        }
    }

    /// One minute of CPU load that glides left; hover to read any moment.
    fn paint_trace(&self, cv: &Canvas, plot: Rect, hot: Color32, time: f64) {
        for k in 0..=2 {
            let y = plot.max.y - plot.height() * k as f32 / 2.0;
            cv.line(
                pos2(plot.min.x, y),
                pos2(plot.max.x, y),
                1.0,
                Color32::from_white_alpha(9),
            );
        }
        let h = &self.vitals.history;
        if h.len() < 2 {
            cv.text_c(
                plot.center(),
                "Reading your processor...",
                13.0,
                false,
                MUTED,
            );
            return;
        }
        let step = plot.width() / (KEEP - 2) as f32;
        let slide = if self.reduced {
            1.0
        } else {
            ((time - self.vitals.last) / STEP).clamp(0.0, 1.0) as f32
        };
        // The newest sample slides in from just past the right edge.
        let x_of = |i: usize| plot.max.x - ((h.len() - 1 - i) as f32 - 1.0 + slide) * step;
        // The axis zooms to the busiest moment on screen, so an idle PC still moves.
        let peak = h.iter().copied().fold(0.0_f32, f32::max);
        let top_load = ((peak * 1.35 * 10.0).ceil() / 10.0).clamp(0.1, 1.0);
        let top_load = if self.reduced {
            top_load
        } else {
            cv.p.ctx()
                .animate_value_with_time(Id::new("cpu-axis"), top_load, 0.6)
        };
        let y_of = |v: f32| plot.max.y - 2.0 - (v / top_load).min(1.0) * (plot.height() - 18.0);
        cv.text(
            pos2(plot.min.x + 21.0, plot.min.y),
            Align::Min,
            &format!("{}%", (top_load * 100.0).round()),
            11.0,
            false,
            theme::FAINT,
            f32::INFINITY,
        );

        let at = |i: isize| h[i.clamp(0, h.len() as isize - 1) as usize];
        const SUB: usize = 4;
        let mut pts = Vec::with_capacity(h.len() * SUB);
        for i in 0..h.len() - 1 {
            let (a, b, c, d) = (
                at(i as isize - 1),
                at(i as isize),
                at(i as isize + 1),
                at(i as isize + 2),
            );
            for s in 0..SUB {
                let t = s as f32 / SUB as f32;
                // Catmull-Rom.
                let v = 0.5
                    * (2.0 * b
                        + (c - a) * t
                        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                        + (3.0 * b - a - 3.0 * c + d) * t * t * t);
                pts.push(pos2(
                    x_of(i) + t * step,
                    y_of(v.clamp(0.0, 1.0)),
                ));
            }
        }
        pts.push(pos2(x_of(h.len() - 1), y_of(h[h.len() - 1])));

        // Draws itself in from the left as the page opens.
        let open = bezier(0.33, 1.0, 0.68, 1.0, (self.fx_t(time) - 0.9) / 1.6);
        let shown = Rect::from_min_max(
            plot.min,
            pos2(plot.min.x + plot.width() * open, plot.max.y),
        );
        let p = cv
            .p
            .with_clip_rect(cv.xf.rect(shown).intersect(cv.p.clip_rect()));

        let pts: Vec<Pos2> = pts.into_iter().map(|q| cv.xf.pt(q)).collect();
        let floor = cv.xf.pt(plot.max).y;
        let top = cv.xf.pt(plot.min).y;
        let col = cv.xf.col(hot);
        let mut m = Mesh::default();
        for (i, q) in pts.iter().enumerate() {
            let k = ((floor - q.y) / (floor - top).max(1.0)).clamp(0.0, 1.0);
            m.colored_vertex(*q, col.gamma_multiply(0.12 + 0.28 * k));
            m.colored_vertex(pos2(q.x, floor), Color32::TRANSPARENT);
            if i > 0 {
                let j = (i * 2) as u32;
                m.add_triangle(j - 2, j - 1, j + 1);
                m.add_triangle(j - 2, j + 1, j);
            }
        }
        p.add(Shape::mesh(m));
        for (w, a) in [(9.0_f32, 0.07), (5.0, 0.14), (2.0, 1.0_f32)] {
            p.add(Shape::line(pts.clone(), Stroke::new(w, col.gamma_multiply(a))));
        }
        // Pulsing dot on "now".
        let now = cv.xf.pt(pos2(
            plot.max.x - 3.0,
            y_of(h[h.len() - 2] + (h[h.len() - 1] - h[h.len() - 2]) * slide),
        ));
        let beat = if self.reduced {
            0.0
        } else {
            (time % 1.6 / 1.6) as f32
        };
        if open >= 1.0 {
            p.circle_filled(now, 4.0 + 10.0 * beat, col.gamma_multiply(0.3 * (1.0 - beat)));
            p.circle_filled(now, 3.5, col);
        }

        // Crosshair readout under the cursor.
        let screen = cv.xf.rect(plot);
        let Some(m) = cv.p.ctx().input(|i| i.pointer.hover_pos()) else {
            return;
        };
        if !screen.contains(m) || !cv.p.clip_rect().contains(m) {
            return;
        }
        let Some(q) = pts
            .iter()
            .min_by(|a, b| (a.x - m.x).abs().total_cmp(&(b.x - m.x).abs()))
        else {
            return;
        };
        if (q.x - m.x).abs() > step * 2.0 {
            return;
        }
        let value = ((floor - 2.0 - q.y) / (floor - top - 18.0).max(1.0)).clamp(0.0, 1.0) * top_load;
        let ago = ((screen.max.x - q.x) / (screen.width() / (KEEP - 2) as f32)) * STEP as f32;
        cv.p.line_segment(
            [pos2(q.x, screen.min.y), pos2(q.x, screen.max.y)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(50)),
        );
        cv.p.circle_filled(*q, 4.0, Color32::WHITE);
        let label = format!("{}% · {:.0}s ago", (value * 100.0).round(), ago.max(0.0));
        let g = cv.p.layout_no_wrap(label, crate::scrollfx::font(12.0, true), TEXT);
        let tx = (q.x + 10.0).min(screen.max.x - g.size().x - 10.0);
        let tag = Rect::from_min_size(pos2(tx, screen.min.y + 2.0), g.size() + vec2(14.0, 8.0));
        cv.p.rect_filled(tag, 6.0, Color32::from_rgb(14, 16, 20));
        cv.p.galley(tag.min + vec2(7.0, 4.0), g, TEXT);
    }
}
