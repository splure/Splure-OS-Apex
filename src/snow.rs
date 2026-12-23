use eframe::egui::{vec2, Color32, Context, Id, LayerId, Order, Rect, Stroke};

struct Flake {
    x: f32,
    y: f32,
    r: f32,
    depth: f32,
    vy: f32,
    sway_amp: f32,
    sway_freq: f32,
    phase: f32,
    rot: f32,
    vr: f32,
    life: f32,
    t: f32,
}

pub struct Snow {
    flakes: Vec<Flake>,
    seed: u64,
}

impl Snow {
    pub fn new() -> Self {
        Self {
            flakes: vec![],
            seed: 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn rnd(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }

    fn make(&mut self, w: f32, h: f32, stagger: bool) -> Flake {
        let depth = 0.5 + self.rnd() * 0.5;
        Flake {
            x: self.rnd() * w,
            y: -10.0 + self.rnd() * h * 0.95,
            r: (5.0 + self.rnd() * 7.0) * depth,
            depth,
            vy: (14.0 + self.rnd() * 14.0) * depth,
            sway_amp: 8.0 + self.rnd() * 16.0,
            sway_freq: 0.5 + self.rnd() * 0.6,
            phase: self.rnd() * std::f32::consts::TAU,
            rot: self.rnd() * std::f32::consts::PI,
            vr: (if self.rnd() < 0.5 { -1.0 } else { 1.0 }) * (0.4 + self.rnd() * 0.8),
            life: 3.6 + self.rnd() * 0.8,
            t: if stagger { self.rnd() * 4.0 } else { 0.0 },
        }
    }

    pub fn paint(&mut self, ctx: &Context, rect: Rect, dt: f32, amount: f32) {
        if amount <= 0.01 {
            self.flakes.clear();
            return;
        }
        let (w, h) = (rect.width(), rect.height());
        let n = ((w * h / 48000.0).round() as usize).clamp(10, 40);
        while self.flakes.len() < n {
            let f = self.make(w, h, true);
            self.flakes.push(f);
        }
        self.flakes.truncate(n);

        for i in 0..self.flakes.len() {
            let f = &mut self.flakes[i];
            f.t += dt;
            if f.t > f.life || f.y > h + 20.0 {
                let nf = self.make(w, h, false);
                self.flakes[i] = nf;
                continue;
            }
            f.y += f.vy * dt;
            f.x += (f.t * f.sway_freq + f.phase).sin() * f.sway_amp * dt;
            f.rot += f.vr * dt;
        }

        let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("snow")));
        for f in &self.flakes {
            let env = (f.t / 0.5).min((f.life - f.t) / 1.2).clamp(0.0, 1.0);
            if env <= 0.0 {
                continue;
            }
            let a = (0.35 + 0.5 * f.depth) * env * amount;
            let st = Stroke::new(
                (f.r * 0.16).max(1.0),
                Color32::from_rgb(0xEE, 0xF3, 0xF8).gamma_multiply(a),
            );
            let o = rect.min + vec2(f.x, f.y);
            let pt = |x: f32, y: f32| {
                let (s, c) = f.rot.sin_cos();
                o + vec2(x * c - y * s, x * s + y * c)
            };
            for k in 0..6 {
                let an = std::f32::consts::FRAC_PI_3 * k as f32;
                let (sn, cs) = an.sin_cos();
                p.line_segment([pt(0.0, 0.0), pt(cs * f.r, sn * f.r)], st);
                let (bx, by, b) = (cs * f.r * 0.55, sn * f.r * 0.55, f.r * 0.3);
                for d in [0.75f32, -0.75] {
                    p.line_segment(
                        [
                            pt(bx, by),
                            pt(bx + (an + d).cos() * b, by + (an + d).sin() * b),
                        ],
                        st,
                    );
                }
            }
        }
    }
}
