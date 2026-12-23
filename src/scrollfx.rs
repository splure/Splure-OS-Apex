use eframe::egui::{
    self, pos2, vec2, Align, Color32, Context, FontFamily, FontId, Key, Painter, Pos2, Rect, Vec2,
};

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

pub fn ease(v: f32) -> f32 {
    1.0 - (1.0 - clamp01(v)).powi(3)
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` timing function, evaluated at progress `x`.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = clamp01(x);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    let f = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if f(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    f(y1, y2, (lo + hi) * 0.5)
}

/// splure.cc's entrance curve, `cubic-bezier(.16, 1, .3, 1)`.
pub fn ease_out_expo(v: f32) -> f32 {
    bezier(0.16, 1.0, 0.3, 1.0, v)
}

/// splure.cc `fadeUp`: opacity 0 -> 1 and 18px rise over 1s after `delay` (seconds of fx time).
pub fn fade_up(t: f32, delay: f32) -> Xf {
    let k = ease_out_expo(t - delay);
    Xf {
        dy: 18.0 * (1.0 - k),
        alpha: k,
        ..Xf::identity()
    }
}

/// splure.cc heading wipe: `clip-path` opens left to right over 2s, `cubic-bezier(.33, 1, .68, 1)`.
/// Returns the visible fraction of the heading's width.
pub fn wipe(t: f32) -> f32 {
    -0.02 + 1.04 * bezier(0.33, 1.0, 0.68, 1.0, t / 2.0)
}

impl Xf {
    /// Applies `o` on top of `self` (offsets add, alpha multiplies).
    pub fn then(self, o: Xf) -> Xf {
        Xf {
            dx: self.dx + o.dx,
            dy: self.dy + o.dy,
            alpha: self.alpha * o.alpha,
            ..self
        }
    }
}

/// Word-by-word headline rise from splure.cc, plus the silver sheen sweep.
#[derive(Clone, Copy)]
pub struct Rise {
    /// Seconds of fx time since the headline started.
    pub t: f32,
    /// Seconds of fx time since the sheen started, if it should play.
    pub sheen: Option<f32>,
}

impl Rise {
    pub fn done() -> Self {
        Self {
            t: 1.0e3,
            sheen: None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Xf {
    pub origin: Pos2,
    pub scale: f32,
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
}

impl Xf {
    pub fn identity() -> Self {
        Self {
            origin: Pos2::ZERO,
            scale: 1.0,
            dx: 0.0,
            dy: 0.0,
            alpha: 1.0,
        }
    }

    pub fn pt(&self, p: Pos2) -> Pos2 {
        self.origin + (p - self.origin) * self.scale + vec2(self.dx, self.dy)
    }

    pub fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.pt(r.min), self.pt(r.max))
    }

    pub fn col(&self, c: Color32) -> Color32 {
        c.gamma_multiply(self.alpha)
    }
}

pub fn item_xf(rect: Rect, area: Rect, lag: f32, remaining: f32) -> Xf {
    let vh = area.height();
    let top = rect.min.y - area.min.y;
    let bot = rect.max.y - area.min.y;
    let bonus = (vh * 0.28 + 40.0 - remaining).max(0.0);
    let enter = ease((vh * (0.97 - lag) + bonus - top) / (vh * 0.28));
    let exit = if top >= 0.0 {
        1.0
    } else {
        ease(bot / rect.height().max(40.0))
    };
    let v = enter.min(exit);
    Xf {
        origin: pos2(rect.center().x, rect.min.y + rect.height() * 0.4),
        scale: 0.965 + 0.035 * v,
        dx: 0.0,
        dy: (1.0 - enter) * 40.0 - (1.0 - exit) * 26.0,
        alpha: v,
    }
}

pub struct Scroll {
    pub target: f32,
    pub cur: f32,
}

impl Scroll {
    pub fn new() -> Self {
        Self {
            target: 0.0,
            cur: 0.0,
        }
    }

    pub fn moving(&self) -> bool {
        self.target != self.cur
    }

    pub fn reset(&mut self) {
        self.target = 0.0;
        self.cur = 0.0;
    }

    pub fn update(&mut self, ctx: &Context, max: f32, vh: f32, dt: f32, hovered: bool) {
        let (wheel, pgdn, pgup, home, end, down, up) = ctx.input(|i| {
            (
                i.raw_scroll_delta.y,
                i.key_pressed(Key::PageDown),
                i.key_pressed(Key::PageUp),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
            )
        });
        let wheel = if hovered { wheel } else { 0.0 };
        let mut t = self.target - wheel * 1.6;
        if pgdn {
            t += vh * 0.9;
        }
        if pgup {
            t -= vh * 0.9;
        }
        if down {
            t += 70.0;
        }
        if up {
            t -= 70.0;
        }
        if home {
            t = 0.0;
        }
        if end {
            t = max;
        }
        self.target = t.clamp(0.0, max.max(0.0));

        let k = 1.0 - (1.0 - 0.14f32).powf(dt * 60.0);
        self.cur += (self.target - self.cur) * k;
        if (self.target - self.cur).abs() < 0.1 {
            self.cur = self.target;
        }
        self.cur = self.cur.clamp(0.0, max.max(0.0));
    }
}

pub fn font(size: f32, bold: bool) -> FontId {
    FontId::new(
        size,
        if bold {
            FontFamily::Name("bold".into())
        } else {
            FontFamily::Proportional
        },
    )
}

pub fn measure(p: &Painter, s: &str, size: f32, bold: bool, wrap: f32) -> Vec2 {
    p.layout(s.to_string(), font(size, bold), Color32::WHITE, wrap)
        .size()
}

pub fn text_h(p: &Painter, s: &str, size: f32, bold: bool, wrap: f32) -> f32 {
    measure(p, s, size, bold, wrap).y
}

pub struct Canvas<'a> {
    pub p: &'a Painter,
    pub xf: Xf,
}

impl<'a> Canvas<'a> {
    pub fn fill(&self, r: Rect, radius: f32, c: Color32) {
        self.p
            .rect_filled(self.xf.rect(r), radius * self.xf.scale, self.xf.col(c));
    }

    pub fn stroke(&self, r: Rect, radius: f32, w: f32, c: Color32) {
        self.p.rect_stroke(
            self.xf.rect(r),
            radius * self.xf.scale,
            egui::Stroke::new(w, self.xf.col(c)),
        );
    }

    pub fn circle(&self, c: Pos2, r: f32, col: Color32) {
        self.p
            .circle_filled(self.xf.pt(c), r * self.xf.scale, self.xf.col(col));
    }

    pub fn line(&self, a: Pos2, b: Pos2, w: f32, c: Color32) {
        self.p.line_segment(
            [self.xf.pt(a), self.xf.pt(b)],
            egui::Stroke::new(w * self.xf.scale, self.xf.col(c)),
        );
    }

    pub fn text(
        &self,
        pos: Pos2,
        anchor: Align,
        s: &str,
        size: f32,
        bold: bool,
        col: Color32,
        wrap: f32,
    ) -> Vec2 {
        let g = self.p.layout(
            s.to_string(),
            font(size * self.xf.scale, bold),
            self.xf.col(col),
            wrap * self.xf.scale,
        );
        let gs = g.size();
        let mut at = self.xf.pt(pos);
        match anchor {
            Align::Min => {}
            Align::Center => at.x -= gs.x / 2.0,
            Align::Max => at.x -= gs.x,
        }
        self.p.galley(at, g, col);
        gs / self.xf.scale
    }

    /// Silver headline whose words rise into place one after another (splure.cc `rise`):
    /// each word starts 115% of a line lower inside its own clip, 1.1s each, 0.08s apart.
    pub fn text_rise(
        &self,
        pos: Pos2,
        s: &str,
        size: f32,
        bold: bool,
        wrap: f32,
        fx: Rise,
    ) -> Vec2 {
        let g = self.p.layout(
            s.to_string(),
            font(size * self.xf.scale, bold),
            Color32::WHITE,
            wrap * self.xf.scale,
        );
        let gs = g.size();
        let at = self.xf.pt(pos);
        let ppp = self.p.ctx().pixels_per_point();
        let at = pos2((at.x * ppp).round() / ppp, (at.y * ppp).round() / ppp);
        let [tw, th] = self.p.ctx().fonts(|f| f.font_image_size());
        let uvn = vec2(1.0 / tw as f32, 1.0 / th as f32);
        let em = size * self.xf.scale;

        // Sheen: `linear-gradient(100deg, transparent 40%, #fff 50%, transparent 60%)`,
        // 250% wide, swept from background-position 200% to -100% with ease-in-out over 1.8s.
        let w = gs.x.max(1.0);
        let sheen = fx.sheen.filter(|&s| s > 0.0 && s < 1.8).map(|s| {
            let p = 2.0 - 3.0 * bezier(0.42, 0.0, 0.58, 1.0, s / 1.8);
            -1.5 * w * p + 1.25 * w
        });

        let mut word = 0usize;
        for row in &g.rows {
            let mut words: Vec<f32> = vec![];
            let mut in_word = false;
            for gl in &row.glyphs {
                if gl.chr.is_whitespace() {
                    in_word = false;
                } else {
                    if !in_word {
                        words.push(gl.pos.x);
                    }
                    in_word = true;
                }
            }
            let first = word;
            word += words.len();
            let line = Rect::from_min_max(
                at + vec2(row.rect.min.x - 0.12 * em, row.rect.min.y),
                at + vec2(row.rect.max.x + 0.12 * em, row.rect.max.y + 0.14 * em),
            );
            let p = self.p.with_clip_rect(line.intersect(self.p.clip_rect()));
            let m = &row.visuals.mesh;
            let mut mesh = egui::Mesh::with_texture(egui::TextureId::default());
            mesh.indices.extend(m.indices.iter().copied());
            for quad in m.vertices.chunks_exact(4) {
                let cx = quad.iter().map(|v| v.pos.x).sum::<f32>() / quad.len() as f32;
                let wi = words.iter().rposition(|&x0| x0 <= cx).unwrap_or(0);
                let k = ease_out_expo((fx.t - (0.15 + (first + wi) as f32 * 0.08)) / 1.1);
                let dy = (1.0 - k) * 1.15 * (row.rect.height() + 0.14 * em);
                for v in quad {
                    let mut col = Color32::WHITE;
                    if let Some(c) = sheen {
                        let d = v.pos.x * 0.985 + v.pos.y * 0.174;
                        let s = clamp01(1.0 - (d - c).abs() / (0.25 * w));
                        col = crate::theme::mix(col, Color32::WHITE, s);
                    }
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: at + v.pos.to_vec2() + vec2(0.0, dy),
                        uv: (v.uv.to_vec2() * uvn).to_pos2(),
                        color: self.xf.col(col),
                    });
                }
            }
            p.add(egui::Shape::mesh(mesh));
        }
        gs / self.xf.scale
    }

    pub fn text_c(&self, c: Pos2, s: &str, size: f32, bold: bool, col: Color32) {
        let g = self.p.layout_no_wrap(
            s.to_string(),
            font(size * self.xf.scale, bold),
            self.xf.col(col),
        );
        let at = self.xf.pt(c) - g.size() / 2.0;
        self.p.galley(at, g, col);
    }

    pub fn icon(&self, c: Pos2, glyph: &str, size: f32, col: Color32) {
        let f = FontId::new(size * self.xf.scale, FontFamily::Name("icons".into()));
        let g = self
            .p
            .layout_no_wrap(glyph.to_string(), f, self.xf.col(col));
        let at = self.xf.pt(c) - g.size() / 2.0;
        self.p.galley(at, g, col);
    }
}
