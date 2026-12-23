use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Mesh, Rect, Sense, Shape, Ui,
};

use super::widgets::{gradient, toggle, CLICK};
use super::{ApexApp, Page, PAGES, VERSION};
use crate::scrollfx::{font, Canvas, Xf};
use crate::theme::{self, Theme, FAINT, MUTED, TEXT};

impl ApexApp {
    pub(super) fn titlebar(&mut self, ui: &mut Ui, ctx: &Context, th: &Theme, now: f64) {
        use egui::ViewportCommand as Cmd;
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        let bw = 46.0;
        let bh = 36.0;
        let glyphs = [
            "\u{E921}",
            if maximized { "\u{E923}" } else { "\u{E922}" },
            "\u{E8BB}",
        ];
        let fallback = ["\u{2013}", "\u{25A1}", "\u{2715}"];
        let mut btn_rects = vec![];
        for k in 0..3 {
            let r = Rect::from_min_size(
                pos2(rect.max.x - bw * (3 - k) as f32, rect.min.y),
                vec2(bw, bh),
            );
            btn_rects.push(r);
        }

        let drag = Rect::from_min_max(rect.min, pos2(btn_rects[0].min.x, rect.max.y));
        let dr = ui.interact(
            drag,
            Id::new("titlebar-drag"),
            Sense {
                click: true,
                drag: true,
                focusable: false,
            },
        );
        if dr.double_clicked() {
            ctx.send_viewport_cmd(Cmd::Maximized(!maximized));
        } else if dr.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(Cmd::StartDrag);
        }

        for (k, r) in btn_rects.iter().enumerate() {
            let resp = ui.interact(*r, Id::new(("caption", k)), CLICK);
            let h = ctx.animate_bool_with_time(Id::new(("caption-h", k)), resp.hovered(), 0.08);
            let down = resp.is_pointer_button_down_on();
            let bg = if k == 2 {
                theme::with_alpha(
                    Color32::from_rgb(0xC4, 0x2B, 0x1C),
                    ((if down { 0.8 } else { 1.0 }) * 255.0 * h) as u8,
                )
            } else {
                Color32::from_rgba_unmultiplied(
                    255,
                    255,
                    255,
                    ((if down { 0x0A } else { 0x0F }) as f32 * h) as u8,
                )
            };
            painter.rect_filled(*r, 0.0, bg);
            let col = if k == 2 {
                theme::mix(TEXT, Color32::WHITE, h)
            } else {
                TEXT
            };
            let cv = Canvas {
                p: &painter,
                xf: Xf::identity(),
            };
            if self.icons_ok {
                cv.icon(r.center(), glyphs[k], 10.0, col);
            } else {
                cv.text_c(r.center(), fallback[k], 12.0, false, col);
            }
            if resp.clicked() {
                match k {
                    0 => ctx.send_viewport_cmd(Cmd::Minimized(true)),
                    1 => ctx.send_viewport_cmd(Cmd::Maximized(!maximized)),
                    _ => ctx.send_viewport_cmd(Cmd::Close),
                }
            }
        }

        let cy = rect.min.y + bh / 2.0 + 2.0;
        self.finder(ui, ctx, th, rect, cy, now);
    }

    pub(super) fn resize_edges(&self, ctx: &Context) {
        use egui::viewport::ResizeDirection as D;
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let r = ctx.screen_rect();
        let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let m = 6.0;
        let (l, rt, t, b) = (
            p.x - r.min.x < m,
            r.max.x - p.x < m,
            p.y - r.min.y < m,
            r.max.y - p.y < m,
        );
        let dir = match (l, rt, t, b) {
            (true, _, true, _) => D::NorthWest,
            (_, true, true, _) => D::NorthEast,
            (true, _, _, true) => D::SouthWest,
            (_, true, _, true) => D::SouthEast,
            (true, ..) => D::West,
            (_, true, ..) => D::East,
            (_, _, true, _) => D::North,
            (.., true) => D::South,
            _ => return,
        };
        ctx.set_cursor_icon(match dir {
            D::North | D::South => CursorIcon::ResizeVertical,
            D::East | D::West => CursorIcon::ResizeHorizontal,
            D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
            _ => CursorIcon::ResizeNeSw,
        });
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

impl ApexApp {
    pub(super) fn sidebar(&mut self, ui: &mut Ui, ctx: &Context, th: &Theme) -> Option<Page> {
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        let mut goto = None;

        let t0 = Color32::from_rgba_unmultiplied(5, 5, 5, 0);
        let t1 = Color32::from_rgba_unmultiplied(5, 5, 5, 0x59);
        let mut m = Mesh::default();
        let split = rect.min.y + rect.height() * 0.2;
        gradient(
            &mut m,
            Rect::from_min_max(rect.min, pos2(rect.max.x, split)),
            t0,
            t1,
        );
        gradient(
            &mut m,
            Rect::from_min_max(pos2(rect.min.x, split), rect.max),
            t1,
            t1,
        );
        painter.add(Shape::Mesh(m.into()));

        let top = rect.min.y + 10.0;
        let logo = Rect::from_min_size(pos2(rect.min.x + 18.0, top), vec2(40.0, 40.0));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if let Some(t) = &self.logo {
            if self.xm < 1.0 {
                painter.image(
                    t.id(),
                    logo,
                    uv,
                    Color32::WHITE.gamma_multiply(1.0 - self.xm),
                );
            }
        }
        if let Some(t) = &self.xmas_logo {
            if self.xm > 0.0 {
                painter.image(t.id(), logo, uv, Color32::WHITE.gamma_multiply(self.xm));
            }
        }
        let name = painter.layout_no_wrap("Splure OS Apex".into(), font(17.0, true), Color32::WHITE);
        let bx = logo.max.x + 12.0;
        let by = logo.center().y - name.size().y / 2.0;
        painter.galley(pos2(bx, by), name, Color32::WHITE);

        let mut y = logo.max.y + 14.0 + 4.0 + 2.0;
        for (i, p) in PAGES.iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.min.x + 6.0, y), vec2(rect.width() - 12.0, 40.0));
            let id = Id::new(("nav", i));
            let resp = ui.interact(r, id, CLICK);
            let h = ctx.animate_bool_with_time(id.with("h"), resp.hovered(), 0.1);
            let selected = *p == self.page;
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            let bg = if selected {
                Color32::from_rgba_unmultiplied(255, 255, 255, 0x0F)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, (15.0 * h) as u8)
            };
            painter.rect_filled(r, 6.0, bg);
            let col = if selected {
                Color32::WHITE
            } else {
                theme::mix(MUTED, TEXT, h)
            };
            let mut tx = r.min.x + 16.0;
            if self.icons_ok {
                let cv = Canvas {
                    p: &painter,
                    xf: Xf::identity(),
                };
                cv.icon(pos2(tx + 9.0, r.center().y), p.icon(), 18.0, col);
                tx += 18.0 + 12.0;
            }
            painter.text(
                pos2(tx, r.center().y),
                Align2::LEFT_CENTER,
                p.title(),
                font(14.0, false),
                col,
            );
            if resp.clicked() {
                goto = Some(*p);
            }
            y += 44.0;
        }

        let ver = painter.layout_no_wrap(VERSION.into(), font(11.0, false), FAINT);
        let vy = rect.max.y - 14.0 - ver.size().y;
        painter.galley(pos2(rect.min.x + 18.0, vy), ver, FAINT);
        let above = if self.in_season { vy - 8.0 - 20.0 } else { vy };
        if !self.restart_list.is_empty() {
            let y = above - 8.0 - 8.0;
            painter.circle_filled(pos2(rect.min.x + 22.0, y), 4.0, theme::WARN);
            painter.text(
                pos2(rect.min.x + 34.0, y),
                Align2::LEFT_CENTER,
                format!("Restart pending ({})", self.restart_list.len()),
                font(12.0, false),
                MUTED,
            );
        }
        if self.in_season {
            let row = vy - 8.0 - 20.0;
            painter.text(
                pos2(rect.min.x + 18.0, row + 10.0),
                Align2::LEFT_CENTER,
                "Christmas theme",
                font(14.0, false),
                MUTED,
            );
            let sw = Rect::from_min_size(pos2(rect.max.x - 18.0 - 40.0, row), vec2(40.0, 20.0));
            let sid = Id::new("xmas-switch");
            let sresp = ui.interact(sw, sid, CLICK);
            if sresp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if sresp.clicked() {
                self.xmas = !self.xmas;
            }
            let t = ctx.animate_bool_with_time(sid, self.xmas, 0.12);
            toggle(
                &Canvas {
                    p: &painter,
                    xf: Xf::identity(),
                },
                sw.center(),
                t,
                th.accent,
                sresp.hovered(),
            );
        }

        goto
    }
}
