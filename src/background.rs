use eframe::egui::{
    pos2, vec2, Color32, ColorImage, Context, LayerId, Mesh, Pos2, Rect, Shape, TextureHandle,
    TextureOptions,
};

use std::sync::{Arc, Mutex};

use eframe::egui::layers::ShapeIdx;
use eframe::glow;

use crate::gpu::{GpuBg, Uniforms};
use crate::theme::BG;

const SCALE: f32 = 0.16;
const MIN_FRAME: f64 = 1.0 / 30.0;
const START_TIME: f32 = 300.0;
const OPACITY: f32 = 0.22;
const PHOTO_OPACITY: f32 = 0.38;
/// Aurora saturation; splure.cc runs it at 0 (grayscale).
/// Normal theme keeps almost no blue; the Christmas green sits at medium saturation.
fn saturation(xm: f32) -> f32 {
    1.0 - 0.38 * xm
}
const ZOOM: f32 = 0.8;
const SLOTS: usize = 6;

pub struct Aurora {
    slots: Vec<ShapeIdx>,
    gpu: Option<Arc<Mutex<GpuBg>>>,
    tex: Option<TextureHandle>,
    photo: Option<TextureHandle>,
    #[allow(dead_code)]
    dot: TextureHandle,
    last: f64,
    mx: f32,
    my: f32,
    sc: f32,
}

#[derive(Clone, Copy)]
struct P {
    w: usize,
    h: usize,
    asp: f32,
    time: f32,
    mx: f32,
    my: f32,
    sc: f32,
    xm: f32,
}

impl Aurora {
    pub fn new(ctx: &Context, gl: Option<&Arc<glow::Context>>) -> Self {
        let n = 64usize;
        let mut px = vec![Color32::TRANSPARENT; n * n];
        for y in 0..n {
            for x in 0..n {
                let mut cov = 0.0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let fx = (x as f32 + (sx as f32 + 0.5) / 4.0) / 4.0 - 8.0;
                        let fy = (y as f32 + (sy as f32 + 0.5) / 4.0) / 4.0 - 8.0;
                        if fx * fx + fy * fy <= 1.1 * 1.1 {
                            cov += 1.0 / 16.0;
                        }
                    }
                }
                px[y * n + x] = Color32::from_rgba_unmultiplied(255, 255, 255, (19.0 * cov) as u8);
            }
        }
        let dot = ctx.load_texture(
            "dot",
            ColorImage {
                size: [n, n],
                pixels: px,
            },
            TextureOptions::LINEAR,
        );
        Self {
            slots: Vec::new(),
            gpu: gl
                .and_then(|gl| GpuBg::new(gl))
                .map(|g| Arc::new(Mutex::new(g))),
            tex: None,
            photo: load_photo(ctx),
            dot,
            last: -1.0,
            mx: 0.5,
            my: 0.5,
            sc: 0.0,
        }
    }

    pub fn paint(
        &mut self,
        ctx: &Context,
        rect: Rect,
        scroll_target: f32,
        xm: f32,
        time: f64,
        cards: Vec<([f32; 4], f32)>,
    ) {
        let (now, hover) = ctx.input(|i| (i.time, i.pointer.hover_pos()));
        let dt = if self.last < 0.0 {
            MIN_FRAME
        } else {
            (now - self.last).min(0.1)
        };
        let due = self.gpu.is_some() || now - self.last >= MIN_FRAME || self.last < 0.0;

        let first = self.last < 0.0;
        if due {
            self.last = now;
            if let Some(p) = hover {
                let tx = ((p.x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
                let ty = 1.0 - ((p.y - rect.min.y) / rect.height()).clamp(0.0, 1.0);
                let k = 1.0 - (-(dt as f32) * 2.45).exp();
                self.mx += (tx - self.mx) * k;
                self.my += (ty - self.my) * k;
            }
            self.sc += (scroll_target - self.sc) * (1.0 - (-(dt as f32) * 3.7).exp());
            if first {
                self.sc = scroll_target;
            }
        }

        if due && self.gpu.is_none() {
            let w = ((rect.width() * SCALE) as usize).max(2);
            let h = ((rect.height() * SCALE) as usize).max(2);
            let p = P {
                w,
                h,
                asp: w as f32 / h as f32,
                time: time as f32 + START_TIME,
                mx: self.mx,
                my: self.my,
                sc: self.sc,
                xm,
            };
            let img = render(p);
            match &mut self.tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("aurora", img, TextureOptions::LINEAR)),
            }
        }

        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let mut out: Vec<Shape> = vec![Shape::rect_filled(rect, 0.0, BG)];

        if xm > 0.002 {
            if let Some(ph) = &self.photo {
                let [iw, ih] = ph.size();
                let s = (rect.width() / iw as f32).max(rect.height() / ih as f32);
                let r = Rect::from_center_size(rect.center(), vec2(iw as f32 * s, ih as f32 * s));
                out.push(Shape::image(
                    ph.id(),
                    r,
                    uv,
                    Color32::WHITE.gamma_multiply(PHOTO_OPACITY * xm),
                ));
            }
        }

        if let Some(gpu) = &self.gpu {
            let u = Uniforms {
                time: time as f32 + START_TIME,
                mouse: [self.mx, self.my],
                scroll: self.sc,
                xmas: xm,
                saturation: saturation(xm),
                alpha: OPACITY,
                cards,
            };
            out.push(Shape::Callback(GpuBg::callback(gpu, rect, u)));
            self.commit(ctx, out);
            return;
        }

        if let Some(t) = &self.tex {
            out.push(Shape::image(
                t.id(),
                rect,
                uv,
                Color32::WHITE.gamma_multiply(OPACITY),
            ));
        }

        if xm > 0.002 {
            let mut m = Mesh::default();
            radial(
                &mut m,
                rect,
                pos2(0.5, 0.0),
                0.8,
                0.7,
                &[(0.0, [229, 72, 77, 0x33]), (1.0, [229, 72, 77, 0])],
                xm,
            );
            radial(
                &mut m,
                rect,
                pos2(0.0, 1.0),
                0.7,
                0.7,
                &[(0.0, [79, 174, 124, 0x26]), (1.0, [79, 174, 124, 0])],
                xm,
            );
            out.push(Shape::Mesh(m.into()));
        }

        let mut m = Mesh::default();
        radial(
            &mut m,
            rect,
            pos2(0.5, 0.42),
            0.707,
            0.820,
            &[
                (0.0, [0, 0, 0, 0]),
                (0.5, [0, 0, 0, 0]),
                (1.0, [0, 0, 0, 0xB3]),
            ],
            1.0 - xm,
        );
        radial(
            &mut m,
            rect,
            pos2(0.5, 0.0),
            0.707,
            1.414,
            &[
                (0.0, [8, 10, 9, 0]),
                (0.9, [8, 10, 9, 0x8C]),
                (1.0, [8, 10, 9, 0x8C]),
            ],
            xm,
        );
        radial(
            &mut m,
            rect,
            pos2(0.5, 0.30),
            0.65,
            0.50,
            &[(0.0, [168, 176, 188, 0x18]), (0.7, [168, 176, 188, 0])],
            1.0 - xm,
        );
        out.push(Shape::Mesh(m.into()));

        self.commit(ctx, out);
    }

    pub fn reserve(&mut self, ctx: &Context) {
        let painter = ctx.layer_painter(LayerId::background());
        self.slots = (0..SLOTS).map(|_| painter.add(Shape::Noop)).collect();
    }

    fn commit(&self, ctx: &Context, out: Vec<Shape>) {
        let painter = ctx.layer_painter(LayerId::background());
        for (idx, shape) in self.slots.iter().zip(out) {
            painter.set(*idx, shape);
        }
    }
}

fn radial(m: &mut Mesh, rect: Rect, c: Pos2, rx: f32, ry: f32, stops: &[(f32, [u8; 4])], k: f32) {
    let (nx, ny) = (40usize, 26usize);
    let base = m.vertices.len() as u32;
    for iy in 0..=ny {
        for ix in 0..=nx {
            let u = ix as f32 / nx as f32;
            let v = iy as f32 / ny as f32;
            let d = (((u - c.x) / rx).powi(2) + ((v - c.y) / ry).powi(2)).sqrt();
            let mut col = stops[stops.len() - 1].1;
            for w in stops.windows(2) {
                if d <= w[1].0 {
                    let t = ((d - w[0].0) / (w[1].0 - w[0].0)).clamp(0.0, 1.0);
                    let l = |a: u8, b: u8| a as f32 + (b as f32 - a as f32) * t;
                    col = [
                        l(w[0].1[0], w[1].1[0]) as u8,
                        l(w[0].1[1], w[1].1[1]) as u8,
                        l(w[0].1[2], w[1].1[2]) as u8,
                        l(w[0].1[3], w[1].1[3]) as u8,
                    ];
                    break;
                }
            }
            m.colored_vertex(
                pos2(
                    rect.min.x + u * rect.width(),
                    rect.min.y + v * rect.height(),
                ),
                Color32::from_rgba_unmultiplied(col[0], col[1], col[2], (col[3] as f32 * k) as u8),
            );
        }
    }
    for iy in 0..ny {
        for ix in 0..nx {
            let i = base + (iy * (nx + 1) + ix) as u32;
            let j = i + (nx + 1) as u32;
            m.add_triangle(i, i + 1, j + 1);
            m.add_triangle(i, j + 1, j);
        }
    }
}

fn render(p: P) -> ColorImage {
    let mut pixels = vec![Color32::BLACK; p.w * p.h];
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(p.h)
        .max(1);
    let rows_per = (p.h + threads - 1) / threads;
    std::thread::scope(|s| {
        for (ci, chunk) in pixels.chunks_mut(rows_per * p.w).enumerate() {
            s.spawn(move || {
                for (i, px) in chunk.iter_mut().enumerate() {
                    let row = ci * rows_per + i / p.w;
                    let col = i % p.w;
                    let c = crate::theme::desat(shade(col, row, &p));
                    *px = Color32::from_rgb(to8(c[0]), to8(c[1]), to8(c[2]));
                }
            });
        }
    });
    ColorImage {
        size: [p.w, p.h],
        pixels,
    }
}

fn to8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

type V3 = [f32; 3];

fn hash(x: f32, y: f32) -> f32 {
    let s = (x * 127.1 + y * 311.7).sin() * 43758.5453;
    s - s.floor()
}

fn noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (mut fx, mut fy) = (x - ix, y - iy);
    fx = fx * fx * (3.0 - 2.0 * fx);
    fy = fy * fy * (3.0 - 2.0 * fy);
    let (a, b) = (hash(ix, iy), hash(ix + 1.0, iy));
    let (c, d) = (hash(ix, iy + 1.0), hash(ix + 1.0, iy + 1.0));
    let top = a + (b - a) * fx;
    let bot = c + (d - c) * fx;
    top + (bot - top) * fy
}

fn fbm(mut x: f32, mut y: f32) -> f32 {
    let (mut v, mut a) = (0.0, 0.5);
    for _ in 0..4 {
        v += a * noise(x, y);
        x = x * 2.02 + 7.3;
        y = y * 2.02 + 7.3;
        a *= 0.5;
    }
    v
}

fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp3(a: V3, b: V3, t: f32) -> V3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn desat(c: V3, sat: f32) -> V3 {
    let l = c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114;
    lerp3([l, l, l], c, sat)
}

fn madd(col: V3, c: V3, k: f32) -> V3 {
    [col[0] + c[0] * k, col[1] + c[1] * k, col[2] + c[2] * k]
}

fn shade(px: usize, py: usize, q: &P) -> V3 {
    let uvx = (px as f32 + 0.5) / q.w as f32;
    let uvy = 1.0 - (py as f32 + 0.5) / q.h as f32;
    let mut x = (uvx - 0.5) * q.asp;
    let mut y = uvy - 0.5;
    let sc = q.sc;
    let xm = q.xm;

    let t = q.time * 0.06 + sc * 0.35;
    y += sc * 0.30;
    x += (sc * 0.9).sin() * 0.18;
    x += (q.mx - 0.5) * 0.06;
    y += (q.my - 0.5) * 0.06;
    x *= ZOOM;
    y *= ZOOM;

    let s3 = ss(0.0, 3.0, sc);

    let qx = fbm(x * 0.7, y * 0.7 + t);
    let qy = fbm(x * 0.7 + 5.2, y * 0.7 - t);
    let wq = 2.0 + 1.6 * s3;
    let (bx, by) = (x * 0.9 + wq * qx, y * 0.9 + wq * qy);
    let rx = fbm(bx + 1.7 + t * 0.8, by + 9.2 + t * 0.8);
    let ry = fbm(bx + 8.3 - t * 0.6, by + 2.8 - t * 0.6);
    let wf = 1.8 + 1.4 * s3;
    let f = fbm(x * 0.8 + wf * rx, y * 0.8 + wf * ry);

    let band = (f - 0.52).abs().min((f - 0.40).abs()).min((f - 0.64).abs());
    let mut ribbon = 1.0 - ss(0.0, 0.10, band);
    let mut ribbon2 = 1.0
        - ss(
            0.0,
            0.22,
            (fbm(x * 0.6 + 1.5 * rx + 11.0, y * 0.6 + 1.5 * ry + 11.0) - 0.48).abs(),
        );
    ribbon = ribbon.powf(1.6);
    ribbon2 = ribbon2.powf(2.2);

    let vx = x * 0.8;
    let vy = y * 1.1 - (0.12 - 0.30 * ss(0.0, 1.2, sc));
    let mut vign = ss(1.6, 0.1, (vx * vx + vy * vy).sqrt());
    vign *= 1.0 - 0.38 * ss(0.3, 2.0, sc);

    // splure.cc palette: accent blue #3BA2E3 over near-black (shown in grayscale via SATURATION)
    let blue_b: V3 = [0.52, 0.55, 0.60];
    let deep_b: V3 = [0.19, 0.20, 0.23];
    let (base_b, ice_b): (V3, V3) = ([0.014, 0.015, 0.018], [0.84, 0.86, 0.90]);

    let (mut base, mut blue, mut deep, mut ice) = (base_b, blue_b, deep_b, ice_b);
    if xm > 0.0005 {
        let gx = uvx * 0.9 + (ry - 0.5) * 0.9 + (t * 2.0 + uvy * 2.5).sin() * 0.12 + sc * 0.12;
        let g = ss(0.25, 0.80, gx);
        let blue_x = lerp3([0.07, 0.38, 0.22], [0.10, 0.46, 0.28], g);
        let deep_x = lerp3([0.03, 0.22, 0.13], [0.04, 0.28, 0.17], g);
        base = lerp3(base_b, [0.016, 0.030, 0.022], xm);
        blue = lerp3(blue_b, blue_x, xm);
        deep = lerp3(deep_b, deep_x, xm);
        ice = lerp3(
            ice_b,
            [blue_x[0] * 1.15, blue_x[1] * 1.15, blue_x[2] * 1.15],
            xm,
        );
    }

    let mut col = base;
    col = madd(col, deep, ribbon2 * 0.45 * vign);
    col = madd(
        col,
        lerp3(blue, ice, (rx + 0.3 * xm).clamp(0.0, 1.0)),
        ribbon * 0.45 * vign,
    );
    col = madd(col, ice, ribbon.powf(3.0) * 0.20 * xm * vign);
    col = madd(col, blue, 0.02 * ss(0.3, 0.9, f) * vign);

    let n = (hash(px as f32 + q.time, py as f32 + q.time) - 0.5) * 0.012;
    let col = desat(col, saturation(xm));
    [col[0] + n, col[1] + n, col[2] + n]
}

fn load_photo(ctx: &Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(include_bytes!("../assets/app-bg.jpg"))
        .ok()?
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let pixels = img
        .pixels()
        .map(|p| {
            let d = crate::theme::desat([p[0] as f32, p[1] as f32, p[2] as f32]);
            Color32::from_rgb(d[0] as u8, d[1] as u8, d[2] as u8)
        })
        .collect();
    Some(ctx.load_texture(
        "app-bg",
        ColorImage { size, pixels },
        TextureOptions::LINEAR,
    ))
}
