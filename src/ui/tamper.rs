use eframe::egui::{self, pos2, vec2, Color32, Context, Id, Key, Order, Rect, Sense, Shape};

use super::widgets::{button, button_size, spinner, Btn};
use super::ApexApp;
use crate::engine::system;
use crate::gpu::Blur;
use crate::scrollfx::{ease, text_h, Canvas, Xf};
use crate::theme::{Theme, GREEN, MUTED};

const POLL: f64 = 0.75;
const HOLD: f64 = 0.9;
const FADE: f64 = 0.3;
const TITLE: &str = "Turn off Tamper Protection";
const BODY: &str = "Windows won't let Microsoft Defender be switched off while Tamper Protection is on. Open Windows Security and switch it off. Splure OS Apex picks it up on its own.";
const WS_TITLE: &str = "Tamper Protection";
const WS_BODY: &str = "Prevents others from tampering with important security features.";
const WS_BLUE: Color32 = Color32::from_rgb(0x4C, 0xC2, 0xFF);

pub struct Tamper {
    pub idx: usize,
    checked: f64,
    opened: Option<f64>,
    done_at: Option<f64>,
    closed_at: Option<f64>,
    queue: bool,
}

impl Tamper {
    pub fn new(idx: usize) -> Self {
        Self {
            idx,
            checked: f64::MIN,
            opened: None,
            done_at: None,
            closed_at: None,
            queue: false,
        }
    }
}

impl ApexApp {
    pub(super) fn needs_tamper_off(&self, i: usize, want: bool) -> bool {
        !want && self.catalog.tweaks[i].id == "defender-on" && system::tamper_on()
    }

    pub(super) fn tamper(&mut self, ctx: &Context, th: &Theme, now: f64) {
        let Some(g) = &mut self.tamper else { return };
        let opened = *g.opened.get_or_insert(now);
        if g.done_at.is_none() && g.closed_at.is_none() && now - g.checked >= POLL {
            g.checked = now;
            if !system::tamper_on() {
                g.done_at = Some(now);
            }
        }
        if g.done_at.is_some_and(|t| now - t >= HOLD) && g.closed_at.is_none() {
            g.closed_at = Some(now);
            g.queue = true;
        }
        let closing = g.closed_at.is_some();
        let done = g.done_at.is_some();
        let a = match g.closed_at {
            Some(t) => 1.0 - (now - t) / FADE,
            None => (now - opened) / FADE,
        }
        .clamp(0.0, 1.0) as f32;
        if closing && a <= 0.0 {
            let g = self.tamper.take().unwrap();
            if g.queue && !self.batch_busy {
                self.queue.insert(g.idx, false);
            }
            return;
        }
        ctx.request_repaint();
        let k = ease(a);
        let screen = ctx.screen_rect();
        let mut cancel = !closing && ctx.input(|i| i.key_pressed(Key::Escape));
        let mut open = false;

        egui::Area::new(Id::new("tamper"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let _ = ui.interact(screen, Id::new("tamper-block"), Sense::click_and_drag());
                let p = ui.painter().clone();
                match &self.blur {
                    Some(b) => {
                        p.add(Shape::Callback(Blur::callback(b, screen, k)));
                    }
                    None => {
                        p.rect_filled(screen, 0.0, Color32::from_black_alpha((150.0 * k) as u8));
                    }
                }

                let w = 460.0f32.min(screen.width() - 48.0);
                let bw = w - 48.0;
                let title_h = text_h(&p, TITLE, 18.0, true, bw);
                let body_h = text_h(&p, BODY, 14.0, false, bw);
                let ws_body_h = text_h(&p, WS_BODY, 12.0, false, bw - 32.0);
                let mock_h = 16.0 + 18.0 + 4.0 + ws_body_h + 14.0 + 20.0 + 16.0;
                let h = 24.0
                    + title_h
                    + 10.0
                    + body_h
                    + 18.0
                    + mock_h
                    + 18.0
                    + 20.0
                    + 22.0
                    + 40.0
                    + 24.0;
                let r = Rect::from_center_size(screen.center(), vec2(w, h));
                let cv = Canvas {
                    p: &p,
                    xf: Xf {
                        origin: r.center(),
                        scale: 0.96 + 0.04 * k,
                        dy: 10.0 * (1.0 - k),
                        alpha: k,
                        ..Xf::identity()
                    },
                };
                let radius = th.radius.max(8.0);
                cv.fill(r, radius, Color32::from_rgb(12, 15, 21));
                cv.stroke(r, radius, 1.0, crate::theme::border());

                let x = r.min.x + 24.0;
                let mut y = r.min.y + 24.0;
                cv.text(
                    pos2(x, y),
                    egui::Align::Min,
                    TITLE,
                    18.0,
                    true,
                    Color32::WHITE,
                    bw,
                );
                y += title_h + 10.0;
                cv.text(pos2(x, y), egui::Align::Min, BODY, 14.0, false, MUTED, bw);
                y += body_h + 18.0;

                let mock = Rect::from_min_size(pos2(x, y), vec2(bw, mock_h));
                cv.fill(mock, 6.0, Color32::from_rgb(0x2B, 0x2B, 0x2B));
                cv.stroke(mock, 6.0, 1.0, Color32::from_rgb(0x3A, 0x3A, 0x3A));
                let mx = mock.min.x + 16.0;
                let mut my = mock.min.y + 16.0;
                cv.text(
                    pos2(mx, my),
                    egui::Align::Min,
                    WS_TITLE,
                    14.0,
                    true,
                    Color32::WHITE,
                    bw,
                );
                my += 18.0 + 4.0;
                cv.text(
                    pos2(mx, my),
                    egui::Align::Min,
                    WS_BODY,
                    12.0,
                    false,
                    Color32::from_rgb(0xC5, 0xC5, 0xC5),
                    bw - 32.0,
                );
                my += ws_body_h + 14.0;
                let cycle = (now % 2.4) / 2.4;
                let on = if done {
                    0.0
                } else {
                    let s = ((cycle - 0.45) / 0.12).clamp(0.0, 1.0) as f32;
                    let back = ((cycle - 0.9) / 0.1).clamp(0.0, 1.0) as f32;
                    1.0 - ease(s) + ease(back)
                };
                ws_toggle(&cv, pos2(mx + 20.0, my + 10.0), on);
                cv.text(
                    pos2(mx + 52.0, my + 2.0),
                    egui::Align::Min,
                    if on > 0.5 { "On" } else { "Off" },
                    14.0,
                    false,
                    Color32::WHITE,
                    80.0,
                );
                y += mock_h + 18.0;

                let c = pos2(x + 8.0, y + 10.0);
                if done {
                    cv.circle(c, 9.0, GREEN);
                    let d = Color32::from_rgb(0, 0, 0);
                    cv.line(c + vec2(-4.0, 0.5), c + vec2(-1.0, 3.5), 1.6, d);
                    cv.line(c + vec2(-1.0, 3.5), c + vec2(4.5, -3.0), 1.6, d);
                } else {
                    spinner(&cv, c, 7.0, now, th.accent);
                }
                cv.text(
                    pos2(x + 26.0, y + 1.0),
                    egui::Align::Min,
                    if done {
                        "Tamper Protection is off."
                    } else {
                        "Waiting for Tamper Protection to turn off..."
                    },
                    14.0,
                    false,
                    if done { Color32::WHITE } else { MUTED },
                    bw - 26.0,
                );

                let pad = vec2(18.0, 11.0);
                let ok = button_size(&p, "Open Windows Security", 14.0, pad);
                let no = button_size(&p, "Cancel", 14.0, pad);
                let by = r.max.y - 24.0 - ok.y;
                let ok_r = Rect::from_min_size(pos2(r.max.x - 24.0 - ok.x, by), ok);
                let no_r = Rect::from_min_size(pos2(ok_r.min.x - 8.0 - no.x, by), no);
                let live = !done && k > 0.9;
                let b = |id: &'static str, rect: Rect, label: &'static str, primary: bool| Btn {
                    id: Id::new(("tamper", id)),
                    rect,
                    label,
                    size: 14.0,
                    primary,
                    enabled: live,
                };
                if button(ui, ctx, &cv, screen, b("no", no_r, "Cancel", false), th) {
                    cancel = true;
                }
                if button(
                    ui,
                    ctx,
                    &cv,
                    screen,
                    b("ok", ok_r, "Open Windows Security", true),
                    th,
                ) {
                    open = true;
                }
            });

        if open {
            system::open_tamper_settings();
        }
        if cancel {
            if let Some(g) = &mut self.tamper {
                g.closed_at.get_or_insert(now);
            }
        }
    }
}

fn ws_toggle(cv: &Canvas, c: egui::Pos2, on: f32) {
    let r = Rect::from_center_size(c, vec2(40.0, 20.0));
    let off = Color32::from_rgba_unmultiplied(0, 0, 0, 0);
    cv.fill(r, 10.0, crate::theme::mix(off, WS_BLUE, on));
    if on < 1.0 {
        cv.stroke(
            r.shrink(0.5),
            9.5,
            1.0,
            Color32::from_rgba_unmultiplied(0xCF, 0xCF, 0xCF, (255.0 * (1.0 - on)) as u8),
        );
    }
    let kx = egui::lerp((r.left() + 10.0)..=(r.right() - 10.0), on);
    let knob = crate::theme::mix(
        Color32::from_rgb(0xCF, 0xCF, 0xCF),
        Color32::from_rgb(0, 0, 0),
        on,
    );
    cv.circle(pos2(kx, c.y), 6.0, knob);
}
