use eframe::egui::{self, pos2, vec2, Align, Color32, Context, Id, Key, Order, Rect, Ui};

use super::pages::matches_filter;
use super::widgets::CLICK;
use super::{slot, AppFilter, ApexApp, Page, PAGES};
use crate::scrollfx::{font, Canvas, Xf};
use crate::theme::{self, Theme, MUTED, TEXT};

const MAX: usize = 8;
const ROW_H: f32 = 44.0;

struct Hit {
    page: Page,
    tweak: Option<usize>,
    name: String,
    sub: String,
}

#[derive(Default)]
pub struct Finder {
    pub text: String,
    sel: usize,
    open: bool,
    list: Option<Rect>,
}

impl ApexApp {
    fn find_hits(&self) -> Vec<Hit> {
        let q = self.finder.text.trim();
        if q.is_empty() {
            return vec![];
        }
        let mut out = vec![];
        for (i, t) in self.catalog.tweaks.iter().enumerate() {
            if !matches_filter(q, &[&t.name, &t.description, &t.group]) {
                continue;
            }
            let Some(page) = PAGES.iter().copied().find(|p| {
                p.category()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&t.category))
            }) else {
                continue;
            };
            let state = if self.tweaks[i].on { "On" } else { "Off" };
            out.push(Hit {
                page,
                tweak: Some(i),
                name: t.name.clone(),
                sub: format!("{}  ·  {}  ·  {state}", page.title(), t.group),
            });
        }
        for (i, a) in self.catalog.apps.iter().enumerate() {
            if !matches_filter(q, &[&a.name, &a.group, &a.id]) {
                continue;
            }
            let state = if self.apps[i].installed {
                "Installed"
            } else {
                "Not installed"
            };
            out.push(Hit {
                page: Page::Apps,
                tweak: None,
                name: a.name.clone(),
                sub: format!("Apps  ·  {}  ·  {state}", a.group),
            });
        }
        out.truncate(MAX);
        out
    }

    fn pick(&mut self, h: &Hit, now: f64) {
        self.go(h.page, now);
        if let Some(s) = slot(h.page) {
            self.tweak_filter[s] = Default::default();
        }
        if h.page == Page::Apps {
            self.app_filter = AppFilter::All;
        }
        if let Some(i) = h.tweak {
            self.expanded.insert(i);
        }
        self.filter = h.name.clone();
        self.scroll.reset();
        self.focus = None;
        self.invalidate();
        self.finder = Finder::default();
    }

    pub(super) fn finder(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        bar: Rect,
        cy: f32,
        now: f64,
    ) {
        let w = 420.0f32.min(bar.width() - 2.0 * 200.0);
        if w < 180.0 {
            return;
        }
        let r = Rect::from_center_size(pos2(bar.center().x, cy), vec2(w, 30.0));
        let id = Id::new("finder");
        let focused = ui.memory(|m| m.has_focus(id));
        let t = ctx.animate_bool_with_time(id.with("f"), focused, 0.12);
        let p = ui.painter().clone();
        let cv = Canvas {
            p: &p,
            xf: Xf::identity(),
        };
        cv.fill(r, 10.0, Color32::from_rgba_unmultiplied(255, 255, 255, 8));
        cv.stroke(
            r,
            10.0,
            1.0,
            theme::mix(
                Color32::from_rgba_unmultiplied(255, 255, 255, 0x1A),
                th.accent,
                t,
            ),
        );
        let mut left = 12.0;
        if self.icons_ok {
            cv.icon(pos2(r.min.x + 20.0, r.center().y), "\u{E721}", 13.0, MUTED);
            left = 34.0;
        }
        let edit = Rect::from_min_max(pos2(r.min.x + left, r.min.y), pos2(r.max.x - 10.0, r.max.y));
        let before = self.finder.text.clone();
        let resp = ui.put(
            edit,
            egui::TextEdit::singleline(&mut self.finder.text)
                .id(id)
                .hint_text("Search tweaks and apps")
                .frame(false)
                .font(font(13.0, false))
                .text_color(TEXT)
                .vertical_align(Align::Center)
                .desired_width(edit.width()),
        );
        if self.finder.text != before {
            self.finder.sel = 0;
            self.finder.open = true;
        }
        if resp.gained_focus() && !self.finder.text.trim().is_empty() {
            self.finder.open = true;
        }

        let hits = self.find_hits();
        let n = hits.len();
        if resp.has_focus() && n > 0 {
            ui.input(|i| {
                if i.key_pressed(Key::ArrowDown) {
                    self.finder.sel = (self.finder.sel + 1) % n;
                }
                if i.key_pressed(Key::ArrowUp) {
                    self.finder.sel = (self.finder.sel + n - 1) % n;
                }
            });
        }
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if ui.input(|i| i.key_pressed(Key::Escape)) && (resp.has_focus() || self.finder.open) {
            self.finder = Finder::default();
            resp.surrender_focus();
            return;
        }
        if enter {
            if let Some(h) = hits.get(self.finder.sel.min(n.saturating_sub(1))) {
                self.pick(h, now);
            }
            return;
        }
        let pressed_outside = ctx.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    !r.contains(pos) && !self.finder.list.is_some_and(|l| l.contains(pos))
                })
        });
        if pressed_outside {
            self.finder.open = false;
        }
        if !self.finder.open || self.finder.text.trim().is_empty() {
            self.finder.list = None;
            return;
        }

        let rows = n.max(1) as f32;
        let list = Rect::from_min_size(
            pos2(r.min.x, r.max.y + 6.0),
            vec2(w, 8.0 + rows * ROW_H + 8.0),
        );
        self.finder.list = Some(list);
        let mut chosen = None;
        egui::Area::new(id.with("list"))
            .order(Order::Foreground)
            .fixed_pos(list.min)
            .show(ctx, |ui| {
                ui.set_min_size(list.size());
                let p = ui.painter().clone();
                let cv = Canvas {
                    p: &p,
                    xf: Xf::identity(),
                };
                cv.fill(list, 10.0, Color32::from_rgb(12, 15, 21));
                cv.stroke(list, 10.0, 1.0, theme::border());
                if hits.is_empty() {
                    cv.text(
                        pos2(list.min.x + 16.0, list.min.y + 8.0 + 13.0),
                        Align::Min,
                        &format!("Nothing matches \"{}\".", self.finder.text.trim()),
                        13.0,
                        false,
                        MUTED,
                        w - 32.0,
                    );
                    return;
                }
                for (k, h) in hits.iter().enumerate() {
                    let row = Rect::from_min_size(
                        pos2(list.min.x + 6.0, list.min.y + 8.0 + k as f32 * ROW_H),
                        vec2(w - 12.0, ROW_H),
                    );
                    let rr = ui.interact(row, id.with(("row", k)), CLICK);
                    if rr.hovered() {
                        self.finder.sel = k;
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if k == self.finder.sel {
                        cv.fill(
                            row,
                            6.0,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 0x12),
                        );
                        cv.fill(
                            Rect::from_min_size(
                                pos2(row.min.x, row.center().y - 8.0),
                                vec2(3.0, 16.0),
                            ),
                            1.5,
                            th.accent,
                        );
                    }
                    cv.text(
                        pos2(row.min.x + 14.0, row.min.y + 6.0),
                        Align::Min,
                        &h.name,
                        14.0,
                        false,
                        TEXT,
                        row.width() - 28.0,
                    );
                    cv.text(
                        pos2(row.min.x + 14.0, row.min.y + 25.0),
                        Align::Min,
                        &h.sub,
                        12.0,
                        false,
                        MUTED,
                        row.width() - 28.0,
                    );
                    if rr.clicked() {
                        chosen = Some(k);
                    }
                }
            });
        if let Some(k) = chosen {
            self.pick(&hits[k], now);
        }
    }
}
