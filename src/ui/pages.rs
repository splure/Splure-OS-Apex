use std::rc::Rc;

use eframe::egui::{self, pos2, vec2, Align, Color32, Context, Id, Painter, Rect, Ui};

use super::widgets::{
    action_bar, badge, badge_w, banner, banner_h, button, button_size, card, checkbox, chip,
    chip_size, faded, focus_ring, hit, log_box, progress, spinner, text_link, toggle, Btn, Hit,
    CHIP_H, CHIP_R,
};
use super::home::{hero_h, spotlight, METER_H};
use super::{AppFilter, ApexApp, Item, LayoutCache, Page, Placed, TweakFilter, VERSION};
use crate::data::Tweak;
use crate::engine::AppMode;
use crate::scrollfx::{fade_up, item_xf, measure, text_h, wipe, Canvas, Xf};
use crate::theme::{self, Theme, MUTED, TEXT, WARN};

const INSTALLED: Color32 = Color32::from_rgb(0x6C, 0xCB, 0x5F);

const LINKS: [(&str, &str, &str); 3] = [
    (theme::IC_CODE, "GitHub", "Source code"),
    (theme::IC_HEART, "Donate", "Support the project"),
    (theme::IC_CHAT, "Discord", "Join our server"),
];

const ACTIONS: [(&str, &str, &str, bool); 5] = [
    ("", "", "Check for updates", false),
    (
        "Reapply Splure defaults",
        "Feature updates can undo tweaks. This re-applies every default Splure tweak that's currently off.",
        "Reapply",
        true,
    ),
    (
        "Create restore point",
        "A safety net before you change a lot at once.",
        "Create",
        false,
    ),
    (
        "Restart Explorer",
        "Refreshes the taskbar and desktop without signing out.",
        "Restart",
        false,
    ),
    (
        "Setup file",
        "Save your tweaks and app picks to a file, or load one to set up another PC the same way.",
        "Export",
        true,
    ),
];

const TWEAK_PAGES: [Page; 3] = [Page::Tweaks, Page::Debloat, Page::Customize];
const SMALL_PAD: egui::Vec2 = egui::Vec2 { x: 18.0, y: 11.0 };
const BAR_H: f32 = 56.0;
const ROW_H: f32 = 30.0;

fn tweak_right(one_way: bool) -> f32 {
    40.0 + 28.0 + 60.0 + if one_way { 64.0 } else { 0.0 }
}

fn step_text(s: &crate::data::Step) -> String {
    let v = s
        .value
        .as_ref()
        .map(|v| match v {
            serde_json::Value::String(x) => x.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    match s.kind.to_ascii_lowercase().as_str() {
        "registry" => format!(
            "{} · {} = {}",
            s.path.as_deref().unwrap_or(""),
            s.name
                .as_deref()
                .filter(|n| !n.is_empty())
                .unwrap_or("(Default)"),
            v
        ),
        "registrydelete" => format!(
            "Delete {} · {}",
            s.path.as_deref().unwrap_or(""),
            s.name.as_deref().unwrap_or("")
        ),
        "registrydeletekey" => format!("Delete key {}", s.path.as_deref().unwrap_or("")),
        "service" => format!(
            "Service {} · Start = {}",
            s.name.as_deref().unwrap_or(""),
            s.start.unwrap_or(0)
        ),
        kind => {
            let mut c = s.command.clone().unwrap_or_default();
            if c.chars().count() > 140 {
                c = c.chars().take(140).collect::<String>() + "...";
            }
            format!("{kind}: {c}")
        }
    }
}

fn details_text(t: &Tweak) -> String {
    let mut lines: Vec<String> = t.apply.iter().map(step_text).collect();
    let mut tail = vec![];
    if t.requires_restart {
        tail.push("Requires restart");
    }
    if t.restart_explorer {
        tail.push("Restarts Explorer");
    }
    tail.push(if t.can_revert {
        "Reversible"
    } else {
        "One-way"
    });
    lines.push(tail.join(" · "));
    lines.join("\n")
}

fn badges(t: &Tweak) -> Vec<(&'static str, Color32)> {
    let mut v = vec![];
    if t.on_by_default {
        v.push(("Recommended", theme::BLUE));
    }
    if t.requires_restart {
        v.push(("Restart", WARN));
    }
    v
}

struct TweakM {
    tw: f32,
    h: f32,
    content: f32,
    details: f32,
}

fn tweak_metrics(p: &Painter, t: &Tweak, cw: f32, expanded: bool) -> TweakM {
    let tw = cw - 40.0 - 20.0 - tweak_right(!t.can_revert);
    let bw: f32 = badges(t).iter().map(|(l, _)| badge_w(p, l) + 6.0).sum();
    let name_h = text_h(p, &t.name, 14.0, false, (tw - bw).max(80.0)).max(18.0);
    let mut h = name_h + 2.0 + text_h(p, &t.description, 12.0, false, tw);
    if let Some(w) = t.warning.as_deref().filter(|w| !w.trim().is_empty()) {
        h += 3.0 + text_h(p, w, 12.0, false, tw);
    }
    let details = if expanded {
        let f = egui::FontId::new(12.0, egui::FontFamily::Monospace);
        p.layout(details_text(t), f, TEXT, cw - 40.0 - 24.0)
            .size()
            .y
            + 20.0
    } else {
        0.0
    };
    let base = (h + 32.0).max(64.0);
    TweakM {
        tw,
        h: base + if expanded { details + 10.0 } else { 0.0 },
        content: h,
        details,
    }
}

fn app_card_h(p: &Painter) -> f32 {
    10.0 + 32.0 + text_h(p, " ", 11.0, false, 100.0) + 10.0
}

pub(super) fn matches_filter(filter: &str, fields: &[&str]) -> bool {
    let hay = fields.join(" ").to_lowercase();
    filter
        .to_lowercase()
        .split_whitespace()
        .all(|term| hay.contains(term))
}

fn clip_line(p: &Painter, s: &str, size: f32, max_w: f32) -> String {
    if measure(p, s, size, false, f32::INFINITY).x <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let t: String = chars[..mid].iter().collect::<String>() + "...";
        if measure(p, &t, size, false, f32::INFINITY).x <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "..."
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

impl ApexApp {
    fn slot(&self) -> Option<usize> {
        super::slot(self.page)
    }

    fn tweak_visible(&self, i: usize) -> bool {
        let t = &self.catalog.tweaks[i];
        if !matches_filter(&self.filter, &[&t.name, &t.description, &t.group]) {
            return false;
        }
        let f = self
            .slot()
            .map(|s| self.tweak_filter[s])
            .unwrap_or_default();
        match f {
            TweakFilter::All => true,
            TweakFilter::Recommended => t.on_by_default,
            TweakFilter::NotApplied => !self.tweaks[i].on,
            TweakFilter::NeedsRestart => t.requires_restart,
        }
    }

    fn app_visible(&self, i: usize) -> bool {
        let a = &self.catalog.apps[i];
        let note = a.note.as_deref().unwrap_or("");
        if !matches_filter(&self.filter, &[&a.name, &a.group, &a.id, note]) {
            return false;
        }
        let st = &self.apps[i];
        match &self.app_filter {
            AppFilter::All => true,
            AppFilter::Installed => st.installed,
            AppFilter::Updates => st.installed && st.upgradable,
            AppFilter::Group(g) => &a.group == g,
        }
    }

    pub(super) fn category_counts(&self, p: Page) -> (usize, usize) {
        let ids = self.tweak_indices(p);
        let on = ids.iter().filter(|&&i| self.tweaks[i].on).count();
        (on, ids.len())
    }

    fn action_text(&self, i: usize) -> (String, String) {
        if i == 0 {
            let brand = match self.catalog.config.brand_name.trim() {
                "" => "Splure",
                b => b,
            };
            (
                format!("{brand} OS Apex {VERSION}"),
                self.maint.update_text.clone(),
            )
        } else {
            (ACTIONS[i].0.to_string(), ACTIONS[i].1.to_string())
        }
    }

    fn action_buttons(&self, p: &Painter, i: usize) -> Vec<(String, bool, bool, egui::Vec2)> {
        let mut v = vec![];
        if i == 0 && self.maint.update_asset.is_some() {
            v.push(("Release notes".to_string(), false, true));
            v.push(("Update now".to_string(), true, !self.maint.busy[0]));
            return v
                .into_iter()
                .map(|(l, pr, en)| {
                    let s = button_size(p, &l, 14.0, SMALL_PAD);
                    (l, pr, en, s)
                })
                .collect();
        }
        if i == 0 && self.maint.update_url.is_some() {
            v.push(("Open download page".to_string(), true, true));
        }
        if i == 4 {
            v.push(("Import".to_string(), false, !self.maint.busy[4]));
        }
        let enabled =
            !self.maint.busy[i] && (i != 0 || !self.catalog.config.update_repo.trim().is_empty());
        v.push((ACTIONS[i].2.to_string(), ACTIONS[i].3, enabled));
        v.into_iter()
            .map(|(l, pr, en)| {
                let s = button_size(p, &l, 14.0, SMALL_PAD);
                (l, pr, en, s)
            })
            .collect()
    }

    fn tool_buttons(&self, p: &Painter, r: usize) -> Vec<(String, bool, bool, egui::Vec2)> {
        self.tk
            .buttons(r)
            .into_iter()
            .map(|b| {
                let s = button_size(p, &b.label, 14.0, SMALL_PAD);
                (b.label, b.primary, b.enabled, s)
            })
            .collect()
    }

    fn dash_cards_h(&self, p: &Painter) -> f32 {
        let rows = (self.catalog.presets.len().max(1)).max(self.activity.len().max(1)) as f32;
        18.0 + text_h(p, "Presets", 13.0, true, 200.0) + 10.0 + rows * ROW_H + 12.0
    }

    fn layout(&self, p: &Painter, lw: f32) -> (Vec<Placed>, Vec<String>, f32) {
        let mut v: Vec<Placed> = Vec::new();
        let mut groups: Vec<String> = Vec::new();
        let mut y = 0.0;
        let group = |v: &mut Vec<Placed>, groups: &mut Vec<String>, y: &mut f32, name: &str| {
            *y += 26.0;
            let h = text_h(p, name, 13.0, true, lw).max(18.0);
            v.push(Placed {
                rect: Rect::from_min_size(pos2(0.0, *y), vec2(lw, h)),
                lag: 0.0,
                item: Item::Group(groups.len()),
            });
            groups.push(name.to_string());
            *y += h + 10.0;
        };

        match self.page {
            Page::Home => {
                y = 28.0;
                let head = hero_h(p, lw);
                v.push(Placed {
                    rect: Rect::from_min_size(pos2(0.0, y), vec2(lw, head)),
                    lag: 0.0,
                    item: Item::Dash,
                });
                y += head + 28.0;
                v.push(Placed {
                    rect: Rect::from_min_size(pos2(0.0, y), vec2(lw, METER_H)),
                    lag: 0.0,
                    item: Item::Meter,
                });
                y += METER_H + 12.0;
                let w = (lw - 24.0) / 3.0;
                let ph = 16.0 + 20.0 + 10.0 + 6.0 + 16.0;
                for k in 0..3 {
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(k as f32 * (w + 12.0), y), vec2(w, ph)),
                        lag: 0.0,
                        item: Item::Progress(k),
                    });
                }
                y += ph + 12.0;
                if !self.restart_list.is_empty() {
                    let bh = 56.0;
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(0.0, y), vec2(lw, bh)),
                        lag: 0.0,
                        item: Item::Banner,
                    });
                    y += bh + 12.0;
                }
                let w2 = (lw - 12.0) / 2.0;
                let ch = self.dash_cards_h(p);
                v.push(Placed {
                    rect: Rect::from_min_size(pos2(0.0, y), vec2(w2, ch)),
                    lag: 0.0,
                    item: Item::Presets,
                });
                v.push(Placed {
                    rect: Rect::from_min_size(pos2(w2 + 12.0, y), vec2(w2, ch)),
                    lag: 0.0,
                    item: Item::Activity,
                });
                y += ch + 24.0;
                let w3 = (lw - 24.0) / 3.0;
                let lh = 26.0
                    + 44.0
                    + 18.0
                    + text_h(p, "GitHub", 18.0, true, w3)
                    + 4.0
                    + text_h(p, "Source code", 15.0, false, w3)
                    + 26.0;
                for k in 0..3 {
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(k as f32 * (w3 + 12.0), y), vec2(w3, lh)),
                        lag: 0.0,
                        item: Item::Link(k),
                    });
                }
                y += lh + 32.0;
            }
            Page::Tweaks | Page::Debloat | Page::Customize => {
                let cw = lw - 12.0;
                let mut last: Option<&str> = None;
                let mut n = 0usize;
                for i in self.tweak_indices(self.page) {
                    if !self.tweak_visible(i) {
                        continue;
                    }
                    let t = &self.catalog.tweaks[i];
                    if last != Some(t.group.as_str()) {
                        last = Some(t.group.as_str());
                        group(&mut v, &mut groups, &mut y, &t.group);
                        n = 0;
                    }
                    let h = tweak_metrics(p, t, cw, self.expanded.contains(&i)).h;
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(0.0, y), vec2(cw, h)),
                        lag: (n % 3) as f32 * 0.03,
                        item: Item::Tweak(i),
                    });
                    y += h + 8.0;
                    n += 1;
                }
            }
            Page::Apps => {
                let cw = lw - 8.0;
                let per = (((cw + 6.0) / 256.0).floor() as usize).max(1);
                let ch = app_card_h(p);
                let mut last: Option<&str> = None;
                let mut k = 0usize;
                for (i, a) in self.catalog.apps.iter().enumerate() {
                    if !self.app_visible(i) {
                        continue;
                    }
                    if last != Some(a.group.as_str()) {
                        if k % per != 0 {
                            y += ch + 6.0;
                        }
                        last = Some(a.group.as_str());
                        group(&mut v, &mut groups, &mut y, &a.group);
                        k = 0;
                    }
                    let col = k % per;
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(col as f32 * 256.0, y), vec2(250.0, ch)),
                        lag: col as f32 * 0.025,
                        item: Item::App(i),
                    });
                    k += 1;
                    if k % per == 0 {
                        y += ch + 6.0;
                    }
                }
                if k % per != 0 {
                    y += ch + 6.0;
                }
            }
            Page::Toolkit => {
                let cw = lw - 8.0;
                for r in 0..self.tk.row_count() {
                    if let Some(name) = self.tk.group_before(r) {
                        group(&mut v, &mut groups, &mut y, &name);
                    }
                    let (title, desc) = self.tk.text(r);
                    let bw: f32 = self
                        .tool_buttons(p, r)
                        .iter()
                        .map(|b| b.3.x + 8.0)
                        .sum::<f32>()
                        - 8.0;
                    let tw = cw - 40.0 - bw - 20.0;
                    let h = (16.0
                        + text_h(p, &title, 14.0, false, tw)
                        + 3.0
                        + text_h(p, &desc, 12.0, false, tw)
                        + 16.0)
                        .max(64.0);
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(0.0, y), vec2(cw, h)),
                        lag: 0.0,
                        item: Item::Action(crate::toolkit::BASE + r),
                    });
                    y += h + 8.0;
                }
            }
            Page::Maintenance => {
                let cw = lw - 8.0;
                for i in 0..ACTIONS.len() {
                    if i == 0 {
                        group(&mut v, &mut groups, &mut y, "Updates");
                    }
                    if i == 1 {
                        group(&mut v, &mut groups, &mut y, "System");
                    }
                    if i == 4 {
                        group(&mut v, &mut groups, &mut y, "Setup");
                    }
                    let (title, desc) = self.action_text(i);
                    let bw: f32 = self
                        .action_buttons(p, i)
                        .iter()
                        .map(|b| b.3.x + 8.0)
                        .sum::<f32>()
                        - 8.0;
                    let tw = cw - 40.0 - bw - 20.0;
                    let h = (16.0
                        + text_h(p, &title, 14.0, false, tw)
                        + 3.0
                        + text_h(p, &desc, 12.0, false, tw)
                        + 16.0)
                        .max(64.0);
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(0.0, y), vec2(cw, h)),
                        lag: 0.0,
                        item: Item::Action(i),
                    });
                    y += h + 8.0;
                }
                group(&mut v, &mut groups, &mut y, "Startup apps");
                let shown: Vec<usize> = self
                    .startup
                    .iter()
                    .flatten()
                    .enumerate()
                    .filter(|(_, s)| matches_filter(&self.filter, &[&s.name, &s.command]))
                    .map(|(k, _)| k)
                    .collect();
                let note = match &self.startup {
                    None => Some("Checking what starts with Windows..."),
                    Some(_) if shown.is_empty() && self.filter.trim().is_empty() => {
                        Some("Nothing starts with Windows.")
                    }
                    _ => None,
                };
                if let Some(text) = note {
                    let h = text_h(p, text, 14.0, false, lw);
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(0.0, y), vec2(lw, h)),
                        lag: 0.0,
                        item: Item::Note(groups.len()),
                    });
                    groups.push(text.to_string());
                    y += h + 8.0;
                }
                for k in shown {
                    v.push(Placed {
                        rect: Rect::from_min_size(pos2(0.0, y), vec2(cw, 64.0)),
                        lag: 0.0,
                        item: Item::Startup(k),
                    });
                    y += 64.0 + 8.0;
                }
            }
        }
        if v.is_empty() && self.page != Page::Home && self.page != Page::Toolkit {
            y += 26.0;
            let text = if self.filter.trim().is_empty() {
                "Nothing here with this filter.".to_string()
            } else {
                format!("Nothing matches \"{}\".", self.filter.trim())
            };
            let h = text_h(p, &text, 14.0, false, lw);
            v.push(Placed {
                rect: Rect::from_min_size(pos2(0.0, y), vec2(lw, h)),
                lag: 0.0,
                item: Item::Note(groups.len()),
            });
            groups.push(text);
            y += h;
        }
        (v, groups, y)
    }

    #[allow(clippy::too_many_arguments)]
    fn header(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        area: Rect,
        inner: Rect,
    ) -> f32 {
        let p = cv.p;
        let busy_page = self
            .tweak_indices(self.page)
            .iter()
            .any(|&i| self.tweaks[i].busy);
        let refresh_enabled = match self.page {
            Page::Apps => !self.apps_pane.busy,
            _ => !busy_page && !self.batch_busy,
        };
        let has_refresh = !matches!(self.page, Page::Maintenance | Page::Toolkit);
        let bs = button_size(p, "Refresh", 14.0, SMALL_PAD);
        let tw = inner.width() - if has_refresh { bs.x + 16.0 } else { 0.0 };
        let fx_t = self.fx_t(ctx.input(|i| i.time));
        let t = cv.text_rise(
            inner.min,
            self.page.title(),
            28.0,
            true,
            tw,
            self.rise(fx_t),
        );
        let lead = Canvas {
            p,
            xf: cv.xf.then(fade_up(fx_t, 0.5)),
        };
        let btns = Canvas {
            p,
            xf: cv.xf.then(fade_up(fx_t, 0.65)),
        };
        let controls = Canvas {
            p,
            xf: cv.xf.then(Xf {
                dy: 0.0,
                ..fade_up(fx_t, 0.65)
            }),
        };
        let cv = &controls;
        let s = lead.text(
            pos2(inner.min.x, inner.min.y + t.y + 4.0),
            Align::Min,
            self.page.subtitle(),
            14.0,
            false,
            MUTED,
            tw,
        );
        if has_refresh {
            let b = Btn {
                id: Id::new(("hdr", self.page.index())),
                rect: Rect::from_min_size(pos2(inner.max.x - bs.x, inner.min.y), bs),
                label: "Refresh",
                size: 14.0,
                primary: false,
                enabled: refresh_enabled,
            };
            if button(ui, ctx, &btns, area, b, th) {
                match self.page {
                    Page::Apps => self.refresh_apps(),
                    p => self.refresh_tweaks(p),
                }
            }
        }
        let mut header_h = t.y + 4.0 + s.y;
        if !matches!(self.page, Page::Maintenance | Page::Toolkit) {
            header_h += 14.0;
            let y = inner.min.y + header_h;
            let sw = 260.0f32.min(inner.width());
            let h = self.search_box(ui, cv, th, pos2(inner.min.x, y), sw);
            let chips_h = self.chips(
                ui,
                ctx,
                th,
                cv,
                area,
                Rect::from_min_max(pos2(inner.min.x + sw + 10.0, y), pos2(inner.max.x, y + h)),
            );
            header_h += h.max(chips_h);
        }
        header_h
    }

    fn app_groups(&self) -> Vec<String> {
        let mut seen: Vec<String> = vec![];
        for a in &self.catalog.apps {
            if !seen.contains(&a.group) {
                seen.push(a.group.clone());
            }
        }
        seen
    }

    fn chip_labels(&self) -> Vec<(String, bool)> {
        if let Some(s) = self.slot() {
            let ids = self.tweak_indices(self.page);
            let f = self.tweak_filter[s];
            let rec = ids
                .iter()
                .filter(|&&i| self.catalog.tweaks[i].on_by_default)
                .count();
            let off = ids.iter().filter(|&&i| !self.tweaks[i].on).count();
            let rs = ids
                .iter()
                .filter(|&&i| self.catalog.tweaks[i].requires_restart)
                .count();
            return vec![
                (format!("All ({})", ids.len()), f == TweakFilter::All),
                (
                    format!("Recommended ({rec})"),
                    f == TweakFilter::Recommended,
                ),
                (format!("Not applied ({off})"), f == TweakFilter::NotApplied),
                (
                    format!("Needs restart ({rs})"),
                    f == TweakFilter::NeedsRestart,
                ),
            ];
        }
        if self.page == Page::Apps {
            let inst = self.apps.iter().filter(|a| a.installed).count();
            let upd = self
                .apps
                .iter()
                .filter(|a| a.installed && a.upgradable)
                .count();
            let mut v = vec![
                ("All".to_string(), self.app_filter == AppFilter::All),
                (
                    format!("Installed ({inst})"),
                    self.app_filter == AppFilter::Installed,
                ),
                (
                    format!("Updates ({upd})"),
                    self.app_filter == AppFilter::Updates,
                ),
            ];
            for g in self.app_groups() {
                let on = self.app_filter == AppFilter::Group(g.clone());
                v.push((g, on));
            }
            return v;
        }
        vec![]
    }

    fn pick_chip(&mut self, k: usize) {
        if let Some(s) = self.slot() {
            self.tweak_filter[s] = [
                TweakFilter::All,
                TweakFilter::Recommended,
                TweakFilter::NotApplied,
                TweakFilter::NeedsRestart,
            ][k.min(3)];
        } else if self.page == Page::Apps {
            self.app_filter = match k {
                0 => AppFilter::All,
                1 => AppFilter::Installed,
                2 => AppFilter::Updates,
                _ => self
                    .app_groups()
                    .get(k - 3)
                    .cloned()
                    .map(AppFilter::Group)
                    .unwrap_or_default(),
            };
        }
        self.invalidate();
        self.scroll.reset();
        self.focus = None;
    }

    #[allow(clippy::too_many_arguments)]
    fn chips(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        clip: Rect,
        r: Rect,
    ) -> f32 {
        let labels = self.chip_labels();
        let mut x = r.min.x;
        let mut y = r.min.y;
        let mut picked = None;
        for (k, (label, on)) in labels.iter().enumerate() {
            let s = chip_size(cv.p, label);
            if x + s.x > r.max.x && x > r.min.x {
                x = r.min.x;
                y += s.y + 6.0;
            }
            let rect = Rect::from_min_size(pos2(x, y), s);
            let id = Id::new(("chip", self.page.index(), k));
            if chip(ui, ctx, cv, clip, rect, id, label, *on, th) {
                picked = Some(k);
            }
            x += s.x + 6.0;
        }
        if let Some(k) = picked {
            self.pick_chip(k);
        }
        y + CHIP_H - r.min.y
    }

    fn search_box(&mut self, ui: &mut Ui, cv: &Canvas, th: &Theme, at: egui::Pos2, w: f32) -> f32 {
        let h = 36.0;
        let r = Rect::from_min_size(at, vec2(w, h));
        let id = Id::new(("search", self.page.index()));
        let focused = ui.memory(|m| m.has_focus(id));
        let t = ui.ctx().animate_bool_with_time(id.with("f"), focused, 0.12);
        cv.fill(r, CHIP_R, Color32::from_rgba_unmultiplied(255, 255, 255, 8));
        cv.stroke(
            r,
            CHIP_R,
            1.0,
            theme::mix(
                Color32::from_rgba_unmultiplied(255, 255, 255, 0x1A),
                th.accent,
                t,
            ),
        );
        let mut left = 14.0;
        if self.icons_ok {
            cv.icon(pos2(r.min.x + 22.0, r.center().y), "\u{E721}", 14.0, MUTED);
            left = 38.0;
        }
        let edit_rect =
            Rect::from_min_max(pos2(r.min.x + left, r.min.y), pos2(r.max.x - 10.0, r.max.y));
        let before = self.filter.clone();
        let resp = ui.put(
            edit_rect,
            egui::TextEdit::singleline(&mut self.filter)
                .id(id)
                .hint_text(
                    egui::RichText::new("Search  (Ctrl+F)")
                        .font(crate::scrollfx::font(14.0, false))
                        .color(cv.xf.col(theme::FAINT)),
                )
                .frame(false)
                .font(crate::scrollfx::font(14.0, false))
                .text_color(cv.xf.col(TEXT))
                .vertical_align(Align::Center)
                .desired_width(edit_rect.width()),
        );
        if self.focus_search {
            resp.request_focus();
            self.focus_search = false;
        } else if resp.gained_focus() && ui.input(|i| i.key_pressed(egui::Key::Tab)) {
            resp.surrender_focus();
        }
        if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.filter.clear();
            resp.surrender_focus();
        }
        if self.filter != before {
            self.invalidate();
            self.scroll.reset();
            self.focus = None;
        }
        h
    }

    fn footer_h(&self, p: &Painter) -> f32 {
        match self.page {
            Page::Tweaks | Page::Debloat | Page::Customize => {
                let banner = if self.restart_list.is_empty() {
                    0.0
                } else {
                    banner_h(p) + 6.0
                };
                10.0 + banner + if self.queue.is_empty() { 16.0 } else { BAR_H }
            }
            Page::Apps => {
                10.0 + BAR_H
                    + if self.show_log && !self.apps_pane.log.is_empty() {
                        118.0
                    } else {
                        0.0
                    }
            }
            Page::Maintenance | Page::Toolkit if !self.maint.log.is_empty() => 10.0 + 150.0,
            _ => 0.0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn footer(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        area: Rect,
        inner: Rect,
        h: f32,
    ) {
        let p = cv.p;
        let mut y = inner.max.y - h + 10.0;
        match self.page {
            Page::Tweaks | Page::Debloat | Page::Customize => {
                if !self.restart_list.is_empty() {
                    let bh = banner_h(p);
                    banner(
                        p,
                        Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), bh)),
                        "Some changes need a restart to take full effect.",
                    );
                    y += bh + 6.0;
                }
                if self.queue.is_empty() {
                    if let Some(s) = self.slot() {
                        cv.text(
                            pos2(inner.min.x, y),
                            Align::Min,
                            &self.tweak_status[s],
                            12.0,
                            false,
                            MUTED,
                            inner.width(),
                        );
                    }
                } else {
                    let r = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), BAR_H));
                    self.queue_bar(ui, ctx, th, cv, area, r);
                }
            }
            Page::Apps => {
                if self.show_log && !self.apps_pane.log.is_empty() {
                    let r = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), 110.0));
                    log_box(p, r, &self.apps_pane.log);
                    y += 118.0;
                }
                let r = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), BAR_H));
                self.apps_bar(ui, ctx, th, cv, area, r);
            }
            Page::Maintenance | Page::Toolkit if !self.maint.log.is_empty() => {
                let r = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), 150.0));
                log_box(p, r, &self.maint.log);
            }
            _ => {}
        }
    }

    fn clipped_text(cv: &Canvas, at: egui::Pos2, w: f32, h: f32, text: String, size: f32) {
        if w <= 20.0 {
            return;
        }
        let clip_r = Rect::from_min_size(at, vec2(w, h));
        let p2 = cv.p.with_clip_rect(clip_r.intersect(cv.p.clip_rect()));
        let g = p2.layout(
            text,
            crate::scrollfx::font(size, false),
            MUTED,
            f32::INFINITY,
        );
        let gy = clip_r.center().y - g.size().y / 2.0;
        p2.galley(pos2(clip_r.min.x, gy), g, MUTED);
    }

    fn queue_bar(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        clip: Rect,
        r: Rect,
    ) {
        action_bar(cv, r);
        let n = self.queue.len();
        let label = format!("Apply {}", plural(n, "change"));
        let bs = button_size(cv.p, &label, 14.0, SMALL_PAD);
        let br = Rect::from_min_size(pos2(r.max.x - 16.0 - bs.x, r.center().y - bs.y / 2.0), bs);
        let apply = Btn {
            id: Id::new("queue-apply"),
            rect: br,
            label: &label,
            size: 14.0,
            primary: true,
            enabled: !self.batch_busy,
        };
        let clicked = button(ui, ctx, cv, clip, apply, th);
        let (dw, discard) = text_link(
            ui,
            ctx,
            cv,
            clip,
            pos2(br.min.x - 16.0, r.center().y),
            Id::new("queue-discard"),
            "Discard",
            13.0,
            MUTED,
        );
        let head = format!("{} queued", plural(n, "change"));
        let hs = measure(cv.p, &head, 14.0, true, f32::INFINITY);
        cv.text(
            pos2(r.min.x + 16.0, r.center().y - hs.y / 2.0),
            Align::Min,
            &head,
            14.0,
            true,
            TEXT,
            f32::INFINITY,
        );
        let names: Vec<&str> = self
            .queue
            .keys()
            .map(|&i| self.catalog.tweaks[i].name.as_str())
            .collect();
        let x0 = r.min.x + 16.0 + hs.x + 10.0;
        let w = br.min.x - 16.0 - dw - 16.0 - x0;
        Self::clipped_text(cv, pos2(x0, r.min.y), w, r.height(), names.join(", "), 13.0);
        if discard {
            self.queue.clear();
        }
        if clicked {
            self.apply_queue(false);
        }
    }

    fn apps_bar(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        clip: Rect,
        r: Rect,
    ) {
        action_bar(cv, r);
        let ok = !self.apps_pane.busy && self.apps_pane.winget_ok;
        let n_inst = self.counts(AppMode::Install);
        let n_un = self.counts(AppMode::Uninstall);
        let n_up = self.counts(AppMode::Upgrade);
        let mut buttons: Vec<(String, bool, bool, AppMode)> = vec![(
            "Uninstall".to_string(),
            false,
            ok && n_un > 0,
            AppMode::Uninstall,
        )];
        if n_up > 0 {
            buttons.push((format!("Update {n_up}"), false, ok, AppMode::Upgrade));
        }
        let install = if n_inst > 0 {
            format!("Install {n_inst}")
        } else {
            "Install".to_string()
        };
        buttons.push((install, true, ok && n_inst > 0, AppMode::Install));
        let sizes: Vec<egui::Vec2> = buttons
            .iter()
            .map(|b| button_size(cv.p, &b.0, 14.0, SMALL_PAD))
            .collect();
        let total: f32 = sizes.iter().map(|s| s.x + 8.0).sum::<f32>() - 8.0;
        let first = r.max.x - 16.0 - total;
        let mut bx = first;
        let mut run = None;
        for (k, (label, primary, enabled, mode)) in buttons.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(bx, r.center().y - sizes[k].y / 2.0), sizes[k]);
            let b = Btn {
                id: Id::new(("apps-bar", k)),
                rect,
                label: label.as_str(),
                size: 14.0,
                primary: *primary,
                enabled: *enabled,
            };
            if button(ui, ctx, cv, clip, b, th) {
                run = Some(*mode);
            }
            bx += sizes[k].x + 8.0;
        }
        let mut text_right = first - 16.0;
        if !self.apps_pane.log.is_empty() {
            let (w, clicked) = text_link(
                ui,
                ctx,
                cv,
                clip,
                pos2(text_right, r.center().y),
                Id::new("apps-log"),
                if self.show_log {
                    "Hide log"
                } else {
                    "Show log"
                },
                13.0,
                MUTED,
            );
            if clicked {
                self.show_log = !self.show_log;
            }
            text_right -= w + 16.0;
        }
        let selected = self.apps.iter().filter(|a| a.selected).count();
        let head = format!("{selected} selected");
        let hs = measure(cv.p, &head, 14.0, true, f32::INFINITY);
        cv.text(
            pos2(r.min.x + 16.0, r.center().y - hs.y / 2.0),
            Align::Min,
            &head,
            14.0,
            true,
            TEXT,
            f32::INFINITY,
        );
        if !self.apps_pane.status.is_empty() {
            let x0 = r.min.x + 16.0 + hs.x + 10.0;
            Self::clipped_text(
                cv,
                pos2(x0, r.min.y),
                text_right - x0,
                r.height(),
                format!("· {}", self.apps_pane.status),
                13.0,
            );
        }
        if let Some(mode) = run {
            self.run_apps(mode, false);
        }
    }

    pub(super) fn content(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        dt: f32,
        now: f64,
    ) -> Option<Page> {
        let area = ui.max_rect();
        let fx_t = self.fx_t(now);
        let page_in = fade_up(fx_t, 0.8);
        let mut goto = None;
        let painter_full = ui.painter().with_clip_rect(area);
        let col =
            Rect::from_center_size(area.center(), vec2(area.width().min(1180.0), area.height()));

        let list = if self.page == Page::Home {
            Rect::from_min_max(
                pos2(col.min.x + 36.0, area.min.y),
                pos2(col.max.x - 36.0, area.max.y),
            )
        } else {
            let inner = Rect::from_min_max(col.min + vec2(36.0, 20.0), col.max - vec2(36.0, 20.0));
            let cv = Canvas {
                p: &painter_full,
                xf: Xf::identity(),
            };
            let header_h = self.header(ui, ctx, th, &cv, area, inner);
            let footer_h = self.footer_h(&painter_full);
            let fcv = Canvas {
                p: &painter_full,
                xf: Xf { dy: 0.0, ..page_in },
            };
            self.footer(ui, ctx, th, &fcv, area, inner, footer_h);
            Rect::from_min_max(
                pos2(inner.min.x, inner.min.y + header_h + 8.0),
                pos2(inner.max.x, inner.max.y - footer_h),
            )
        };

        let painter = ui
            .painter()
            .with_clip_rect(list.expand2(vec2(40.0, 0.0)).intersect(area));
        let ppp = ctx.pixels_per_point();
        let fresh = matches!(&self.layout_cache, Some(c) if c.page == self.page
            && (c.width - list.width()).abs() < 0.5
            && c.ppp == ppp
            && c.version == self.layout_version);
        if !fresh {
            let (items, groups, total) = self.layout(&painter, list.width());
            self.layout_cache = Some(LayoutCache {
                page: self.page,
                width: list.width(),
                ppp,
                version: self.layout_version,
                items: Rc::new(items),
                groups: Rc::new(groups),
                total,
            });
        }
        let (items, groups, total) = match &self.layout_cache {
            Some(c) => (c.items.clone(), c.groups.clone(), c.total),
            None => return goto,
        };

        let vh = list.height();
        self.keyboard(ctx, &items, (total - vh).max(0.0), vh);
        let hovered = self.dialog.is_none()
            && self.tamper.is_none()
            && ctx
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|p| area.contains(p));
        self.scroll
            .update(ctx, (total - vh).max(0.0), vh, dt, hovered);
        if self.reduced {
            self.scroll.cur = self.scroll.target;
        }
        let sy = self.scroll.cur;
        let off = vec2(list.min.x, list.min.y - sy);
        let remaining = (total - vh).max(0.0) - sy;
        let time = ctx.input(|i| i.time);

        for (idx, pl) in items.iter().enumerate() {
            let rs = pl.rect.translate(off);
            if rs.max.y < list.min.y - 80.0 || rs.min.y > list.max.y + 80.0 {
                continue;
            }
            // The category cards sit on the fold, so they skip the scroll-in
            // fade that would leave them dim and low until scrolled.
            let mut xf = if self.reduced || matches!(pl.item, Item::Progress(_)) {
                Xf::identity()
            } else {
                item_xf(rs, list, pl.lag, remaining)
            };
            if !matches!(pl.item, Item::Dash) {
                xf = xf.then(page_in);
            }
            if xf.alpha <= 0.004 {
                continue;
            }
            let id = Id::new(("item", self.page.index(), idx));
            let cv = Canvas { p: &painter, xf };
            let w = rs.width();

            match pl.item {
                Item::Dash => self.paint_dash(ui, ctx, th, &cv, list, rs, id, time),
                Item::Meter => self.paint_meter(th, &cv, rs, time),
                Item::Progress(k) => {
                    let page = TWEAK_PAGES[k];
                    let h = hit(ui, ctx, &cv, list, rs, id, true);
                    card(&cv, rs, th, h.hovered);
                    if !self.reduced {
                        spotlight(&cv, rs, th.radius, th.accent);
                    }
                    let (on, total_c) = self.category_counts(page);
                    let ty = rs.min.y + 16.0;
                    cv.text(
                        pos2(rs.min.x + 18.0, ty),
                        Align::Min,
                        page.title(),
                        14.0,
                        false,
                        TEXT,
                        w,
                    );
                    let c = format!("{on} of {total_c}");
                    let cs = measure(cv.p, &c, 14.0, false, f32::INFINITY);
                    cv.text(
                        pos2(rs.max.x - 18.0 - cs.x, ty),
                        Align::Min,
                        &c,
                        14.0,
                        false,
                        MUTED,
                        f32::INFINITY,
                    );
                    let busy = self
                        .tweak_indices(page)
                        .iter()
                        .any(|&i| self.tweaks[i].busy);
                    let bar = Rect::from_min_size(
                        pos2(rs.min.x + 18.0, rs.max.y - 16.0 - 6.0),
                        vec2(w - 36.0, 6.0),
                    );
                    let frac = if busy {
                        None
                    } else {
                        Some(on as f32 / total_c.max(1) as f32 * page_in.alpha)
                    };
                    progress(&cv, bar, frac, time, th.accent);
                    if h.clicked {
                        goto = Some(page);
                    }
                }
                Item::Banner => self.paint_restart_banner(ui, ctx, th, &cv, list, rs, id),
                Item::Presets => self.paint_presets(ui, ctx, th, &cv, list, rs, id),
                Item::Activity => self.paint_activity(ui, ctx, th, &cv, list, rs, id),
                Item::Link(k) => {
                    let (glyph, title, sub) = LINKS[k];
                    let h = hit(ui, ctx, &cv, list, rs, id, true);
                    let cv = faded(&cv, if h.pressed { 0.8 } else { 1.0 });
                    card(&cv, rs, th, h.hovered);
                    if !self.reduced {
                        spotlight(&cv, rs, th.radius, th.accent);
                    }
                    let b = Rect::from_min_size(rs.min + vec2(26.0, 26.0), vec2(44.0, 44.0));
                    cv.fill(b, 12.0, th.accent_soft);
                    if self.icons_ok {
                        cv.icon(b.center(), glyph, 22.0, th.accent_text);
                    }
                    let ty = b.max.y + 18.0;
                    let t = cv.text(
                        pos2(rs.min.x + 26.0, ty),
                        Align::Min,
                        title,
                        18.0,
                        true,
                        TEXT,
                        w - 52.0,
                    );
                    cv.text(
                        pos2(rs.min.x + 26.0, ty + t.y + 4.0),
                        Align::Min,
                        sub,
                        15.0,
                        false,
                        MUTED,
                        w - 52.0,
                    );
                    if h.clicked {
                        self.open_config_url(["github", "donate", "discord"][k]);
                    }
                }
                Item::Group(g) => {
                    let name = groups[g].clone();
                    let open = if rs.intersects(list) {
                        wipe(self.reveal(id, now))
                    } else {
                        0.0
                    };
                    let a = cv.xf.pt(rs.min);
                    let b = cv.xf.pt(rs.max);
                    let x1 = a.x + (b.x - a.x) * open;
                    let clip = Rect::from_min_max(
                        pos2(a.x - (b.x - a.x) * 0.02, a.y - 0.12 * (b.y - a.y)),
                        pos2(x1, b.y + 0.12 * (b.y - a.y)),
                    );
                    let wp = cv.p.with_clip_rect(clip.intersect(cv.p.clip_rect()));
                    let wcv = Canvas { p: &wp, xf: cv.xf };
                    wcv.text(rs.min, Align::Min, &name, 13.0, true, TEXT, w);
                    self.paint_group_link(ui, ctx, th, &cv, list, rs, id, &name);
                }
                Item::Note(g) => {
                    cv.text(rs.min, Align::Min, &groups[g], 14.0, false, MUTED, w);
                }
                Item::Tweak(i) => self.paint_tweak(ui, ctx, th, &cv, list, rs, id, i),
                Item::App(i) => self.paint_app(ui, ctx, th, &cv, list, rs, id, i),
                Item::Action(i) => self.paint_action(ui, ctx, th, &cv, list, rs, id, i),
                Item::Startup(k) => self.paint_startup(ui, ctx, th, &cv, list, rs, id, k),
            }
            if self.focus == Some(idx) {
                focus_ring(&cv, rs, th.radius, th.accent);
            }
        }

        if total > vh {
            let hh = (vh * vh / total).max(36.0);
            let max = total - vh;
            let y = list.min.y + (sy / max) * (vh - hh);
            let x = if self.page == Page::Home {
                area.max.x - 6.0
            } else {
                list.max.x - 3.0
            };
            painter_full.rect_filled(
                Rect::from_min_size(pos2(x, y), vec2(3.0, hh)),
                1.5,
                Color32::from_rgba_unmultiplied(255, 255, 255, 60),
            );
        }
        goto
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_restart_banner(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
    ) {
        cv.fill(rs, 8.0, Color32::from_rgb(0x43, 0x35, 0x19));
        cv.stroke(rs, 8.0, 1.0, Color32::from_rgb(0x5C, 0x4A, 0x1C));
        let bs = button_size(cv.p, "Restart now", 14.0, SMALL_PAD);
        let br = Rect::from_min_size(pos2(rs.max.x - 12.0 - bs.x, rs.center().y - bs.y / 2.0), bs);
        let n = self.restart_list.len();
        let text = format!(
            "{} {} a restart to take effect: {}.",
            plural(n, "change"),
            if n == 1 { "needs" } else { "need" },
            self.restart_list.join(", ")
        );
        let tw = br.min.x - 16.0 - (rs.min.x + 18.0);
        let g = measure(cv.p, &text, 14.0, false, tw);
        cv.text(
            pos2(rs.min.x + 18.0, rs.center().y - g.y / 2.0),
            Align::Min,
            &text,
            14.0,
            false,
            WARN,
            tw,
        );
        let b = Btn {
            id: id.with("restart"),
            rect: br,
            label: "Restart now",
            size: 14.0,
            primary: false,
            enabled: true,
        };
        if button(ui, ctx, cv, list, b, th) {
            self.dialog = Some(super::Dialog {
                body: "Restart your PC now? Save your work first. Windows restarts in 5 seconds."
                    .into(),
                action: super::Confirm::RestartPc,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_presets(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
    ) {
        card(cv, rs, th, false);
        if !self.reduced {
            spotlight(cv, rs, th.radius, th.accent);
        }
        let w = rs.width();
        let mut y = rs.min.y + 18.0;
        let t = cv.text(
            pos2(rs.min.x + 20.0, y),
            Align::Min,
            "Presets",
            13.0,
            true,
            th.accent_text,
            w,
        );
        y += t.y + 10.0;
        let mut run = None;
        for k in 0..self.catalog.presets.len() {
            let name = self.catalog.presets[k].name.clone();
            let ids = self.preset_indices(k);
            let off = ids.iter().filter(|&&i| !self.tweaks[i].on).count();
            let row = Rect::from_min_size(pos2(rs.min.x + 20.0, y), vec2(w - 40.0, ROW_H));
            let g = measure(cv.p, &name, 14.0, false, f32::INFINITY);
            cv.text(
                pos2(row.min.x, row.center().y - g.y / 2.0),
                Align::Min,
                &name,
                14.0,
                false,
                TEXT,
                f32::INFINITY,
            );
            let info = plural(ids.len(), "tweak");
            let gi = measure(cv.p, &info, 12.0, false, f32::INFINITY);
            cv.text(
                pos2(row.min.x + g.x + 10.0, row.center().y - gi.y / 2.0),
                Align::Min,
                &info,
                12.0,
                false,
                MUTED,
                f32::INFINITY,
            );
            if off == 0 {
                let ga = measure(cv.p, "Applied", 13.0, false, f32::INFINITY);
                cv.text(
                    pos2(row.max.x - ga.x, row.center().y - ga.y / 2.0),
                    Align::Min,
                    "Applied",
                    13.0,
                    false,
                    INSTALLED,
                    f32::INFINITY,
                );
            } else {
                let label = format!("Apply {off}");
                let (_, clicked) = text_link(
                    ui,
                    ctx,
                    cv,
                    list,
                    pos2(row.max.x, row.center().y),
                    id.with(("preset", k)),
                    &label,
                    13.0,
                    th.accent_text,
                );
                if clicked && !self.batch_busy {
                    run = Some((format!("{name} preset"), ids));
                }
            }
            y += ROW_H;
        }
        if let Some((label, ids)) = run {
            self.apply_set(&label, ids);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_activity(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
    ) {
        card(cv, rs, th, false);
        if !self.reduced {
            spotlight(cv, rs, th.radius, th.accent);
        }
        let w = rs.width();
        let mut y = rs.min.y + 18.0;
        let t = cv.text(
            pos2(rs.min.x + 20.0, y),
            Align::Min,
            "Recent activity",
            13.0,
            true,
            th.accent_text,
            w,
        );
        if !self.undo.is_empty() && !self.batch_busy {
            let (_, clicked) = text_link(
                ui,
                ctx,
                cv,
                list,
                pos2(rs.max.x - 20.0, y + t.y / 2.0),
                id.with("undo"),
                "Undo last batch",
                13.0,
                th.accent_text,
            );
            if clicked {
                self.undo_batch(false);
            }
        }
        y += t.y + 10.0;
        if self.activity.is_empty() {
            cv.text(
                pos2(rs.min.x + 20.0, y + 6.0),
                Align::Min,
                "Nothing yet this session.",
                13.0,
                false,
                MUTED,
                w - 40.0,
            );
        }
        for a in &self.activity {
            let cy = y + ROW_H / 2.0;
            let tm = measure(cv.p, &a.time, 12.0, false, f32::INFINITY);
            cv.text(
                pos2(rs.max.x - 20.0 - tm.x, cy - tm.y / 2.0),
                Align::Min,
                &a.time,
                12.0,
                false,
                MUTED,
                f32::INFINITY,
            );
            let line = format!("{} {}", a.verb, a.what);
            let max_w = w - 40.0 - tm.x - 12.0;
            let mut shown = line.clone();
            while shown.chars().count() > 4
                && measure(cv.p, &shown, 13.0, false, f32::INFINITY).x > max_w
            {
                shown = shown.chars().take(shown.chars().count() - 2).collect();
                shown = format!("{}...", shown.trim_end_matches('.'));
            }
            let g = measure(cv.p, &shown, 13.0, false, f32::INFINITY);
            cv.text(
                pos2(rs.min.x + 20.0, cy - g.y / 2.0),
                Align::Min,
                &shown,
                13.0,
                false,
                TEXT,
                f32::INFINITY,
            );
            y += ROW_H;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_group_link(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
        name: &str,
    ) {
        if self.slot().is_none() || self.batch_busy {
            return;
        }
        let rec: Vec<usize> = self
            .tweak_indices(self.page)
            .into_iter()
            .filter(|&i| {
                let t = &self.catalog.tweaks[i];
                t.group == name
                    && t.on_by_default
                    && !self.tweaks[i].on
                    && self.queue.get(&i) != Some(&true)
            })
            .collect();
        if rec.is_empty() {
            return;
        }
        let label = format!("Queue recommended ({})", rec.len());
        let (_, clicked) = text_link(
            ui,
            ctx,
            cv,
            list,
            pos2(rs.max.x - 12.0, rs.center().y),
            id.with("rec"),
            &label,
            12.0,
            th.accent_text,
        );
        if clicked {
            for i in rec {
                self.queue.insert(i, true);
            }
        }
    }

    fn keyboard(&mut self, ctx: &Context, items: &[Placed], max_scroll: f32, vh: f32) {
        if self.dialog.is_some() || self.tamper.is_some() || ctx.wants_keyboard_input() {
            return;
        }
        let nav: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                matches!(
                    p.item,
                    Item::Tweak(_)
                        | Item::App(_)
                        | Item::Action(_)
                        | Item::Startup(_)
                        | Item::Link(_)
                )
            })
            .map(|(i, _)| i)
            .collect();
        if nav.is_empty() {
            return;
        }
        let (tab, shift, act) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Tab) && !i.modifiers.command,
                i.modifiers.shift,
                i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter),
            )
        });
        if tab {
            let n = nav.len();
            let pos = self.focus.and_then(|f| nav.iter().position(|&x| x == f));
            let next = match (pos, shift) {
                (None, false) => 0,
                (None, true) => n - 1,
                (Some(p), false) => (p + 1) % n,
                (Some(p), true) => (p + n - 1) % n,
            };
            self.focus = Some(nav[next]);
            let r = items[nav[next]].rect;
            let target = if r.min.y - 40.0 < self.scroll.target {
                r.min.y - 40.0
            } else if r.max.y + 40.0 > self.scroll.target + vh {
                r.max.y + 40.0 - vh
            } else {
                self.scroll.target
            };
            self.scroll.target = target.clamp(0.0, max_scroll);
        }
        if act {
            if let Some(item) = self.focus.and_then(|f| items.get(f)).map(|p| p.item) {
                match item {
                    Item::Tweak(i) => self.toggle_tweak(i),
                    Item::App(i) if !self.apps_pane.busy => {
                        self.apps[i].selected = !self.apps[i].selected
                    }
                    Item::Action(i) if i >= crate::toolkit::BASE => {
                        let r = i - crate::toolkit::BASE;
                        if let Some(b) = self.tk.buttons(r).into_iter().find(|b| b.enabled) {
                            self.tk.click(r, &b.label);
                            self.invalidate();
                        }
                    }
                    Item::Action(4) => self.export_setup(),
                    Item::Startup(k) => self.toggle_startup(k),
                    Item::Action(i) => {
                        if i != 0 || !self.catalog.config.update_repo.trim().is_empty() {
                            self.maintenance(i, false);
                        }
                    }
                    Item::Link(k) => self.open_config_url(["github", "donate", "discord"][k]),
                    _ => {}
                }
            }
        }
    }

    fn open_config_url(&self, key: &str) {
        let c = &self.catalog.config;
        let url = match key {
            "github" => &c.github,
            "donate" => &c.donate,
            "discord" => &c.discord,
            _ => &c.website,
        };
        let url = if url.trim().is_empty() {
            &c.website
        } else {
            url
        };
        if !url.trim().is_empty() {
            let _ = super::open_url(url.trim());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_tweak(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
        i: usize,
    ) {
        let h = hit(ui, ctx, cv, list, rs, id, false);
        card(cv, rs, th, h.hovered);
        let t = self.catalog.tweaks[i].clone();
        let st = self.tweaks[i].clone();
        let expanded = self.expanded.contains(&i);
        let m = tweak_metrics(cv.p, &t, rs.width(), expanded);
        let base_h = rs.height() - if expanded { m.details + 10.0 } else { 0.0 };
        let top = Rect::from_min_size(rs.min, vec2(rs.width(), base_h));
        let x = rs.min.x + 20.0;
        let mut y = top.center().y - m.content / 2.0;

        let bl = badges(&t);
        let bw: f32 = bl.iter().map(|(l, _)| badge_w(cv.p, l) + 6.0).sum();
        let name_wrap = (m.tw - bw).max(80.0);
        let s = cv.text(
            pos2(x, y),
            Align::Min,
            &t.name,
            14.0,
            false,
            TEXT,
            name_wrap,
        );
        let name_w = measure(cv.p, &t.name, 14.0, false, name_wrap).x;
        let mut bx = x + name_w + 8.0;
        for (label, col) in bl {
            bx += badge(cv, pos2(bx, y + (s.y.min(18.0) - 18.0) / 2.0), label, col) + 6.0;
        }
        y += s.y.max(18.0) + 2.0;
        let s = cv.text(
            pos2(x, y),
            Align::Min,
            &t.description,
            12.0,
            false,
            MUTED,
            m.tw,
        );
        y += s.y;
        if let Some(wn) = t.warning.as_deref().filter(|w| !w.trim().is_empty()) {
            cv.text(pos2(x, y + 3.0), Align::Min, wn, 12.0, false, WARN, m.tw);
        }

        let queued = self.queue.get(&i).copied();
        let shown_on = queued.or(st.target).unwrap_or(st.on);
        let interactive =
            !st.busy && !self.batch_busy && (t.can_revert || !st.on || queued.is_some());
        let sw = Rect::from_center_size(pos2(rs.max.x - 40.0, top.center().y), vec2(40.0, 20.0));
        let sh = if interactive {
            hit(ui, ctx, cv, list, sw, id.with("sw"), true)
        } else {
            Hit::none()
        };
        let a = ctx.animate_bool_with_time(Id::new(("tw", i)), shown_on, 0.12);
        toggle(
            &faded(cv, if interactive { 1.0 } else { 0.45 }),
            sw.center(),
            a,
            th.accent,
            sh.hovered,
        );
        let mut rx = sw.min.x - 12.0;
        if st.busy {
            spinner(
                cv,
                pos2(rx - 8.0, top.center().y),
                7.0,
                ctx.input(|i| i.time),
                th.accent_text,
            );
            rx -= 28.0;
        } else if queued.is_some() {
            let g = measure(cv.p, "Pending", 11.0, true, f32::INFINITY);
            cv.text(
                pos2(rx - g.x, top.center().y - g.y / 2.0),
                Align::Min,
                "Pending",
                11.0,
                true,
                th.accent_text,
                f32::INFINITY,
            );
            rx -= g.x + 12.0;
        }
        if !t.can_revert {
            let g = measure(cv.p, "one-way", 11.0, false, f32::INFINITY);
            cv.text(
                pos2(rx - g.x, top.center().y - g.y / 2.0),
                Align::Min,
                "one-way",
                11.0,
                false,
                MUTED,
                f32::INFINITY,
            );
            rx -= g.x + 12.0;
        }
        let (_, details) = text_link(
            ui,
            ctx,
            cv,
            list,
            pos2(rx, top.center().y),
            id.with("details"),
            if expanded { "Hide details" } else { "Details" },
            12.0,
            MUTED,
        );
        if expanded {
            let r = Rect::from_min_size(
                pos2(rs.min.x + 20.0, top.max.y - 6.0),
                vec2(rs.width() - 40.0, m.details),
            );
            cv.fill(r, 6.0, Color32::from_rgba_unmultiplied(0, 0, 0, 64));
            let f = egui::FontId::new(12.0 * cv.xf.scale, egui::FontFamily::Monospace);
            let g = cv.p.layout(
                details_text(&t),
                f,
                MUTED.gamma_multiply(cv.xf.alpha),
                (r.width() - 24.0) * cv.xf.scale,
            );
            cv.p.galley(cv.xf.pt(r.min + vec2(12.0, 10.0)), g, MUTED);
        }
        if details {
            if expanded {
                self.expanded.remove(&i);
            } else {
                self.expanded.insert(i);
            }
            self.invalidate();
        }
        if sh.clicked {
            self.toggle_tweak(i);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_app(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
        i: usize,
    ) {
        let free = !self.apps_pane.busy;
        let h = hit(ui, ctx, cv, list, rs, id, free);
        card(cv, rs, th, h.hovered && free);
        let a = &self.catalog.apps[i];
        let st = &self.apps[i];
        let t = ctx.animate_bool_with_time(Id::new(("app", i)), st.selected, 0.1);
        let has_line = st.running || !st.status.is_empty();
        let row_c = if has_line {
            rs.min.y + 10.0 + 16.0
        } else {
            rs.center().y
        };
        let bx = Rect::from_min_size(pos2(rs.min.x + 14.0, row_c - 10.0), vec2(20.0, 20.0));
        checkbox(
            &faded(cv, if free { 1.0 } else { 0.5 }),
            bx,
            t,
            th.accent,
            h.hovered && free,
        );
        let (tag, tag_col) = if st.installed && st.upgradable {
            ("Update", WARN)
        } else if st.installed {
            ("Installed", INSTALLED)
        } else {
            ("", MUTED)
        };
        let right = if tag.is_empty() { 0.0 } else { 64.0 };
        let tw = rs.width() - 28.0 - 42.0 - right;
        let g = measure(cv.p, &a.name, 13.0, false, tw);
        cv.text(
            pos2(bx.max.x + 8.0, row_c - g.y / 2.0),
            Align::Min,
            &a.name,
            13.0,
            false,
            TEXT,
            tw,
        );
        if st.running {
            progress(
                cv,
                Rect::from_min_size(
                    pos2(rs.min.x + 14.0 + 32.0, rs.min.y + 10.0 + 34.0),
                    vec2(rs.width() - 14.0 - 32.0 - 14.0, 4.0),
                ),
                None,
                ctx.input(|i| i.time),
                th.accent,
            );
        } else if !st.status.is_empty() {
            cv.text(
                pos2(rs.min.x + 14.0 + 32.0, rs.min.y + 10.0 + 32.0),
                Align::Min,
                &st.status,
                11.0,
                false,
                MUTED,
                tw,
            );
        }
        if !tag.is_empty() {
            let g = measure(cv.p, tag, 11.0, false, f32::INFINITY);
            cv.text(
                pos2(rs.max.x - 14.0 - g.x, row_c - g.y / 2.0),
                Align::Min,
                tag,
                11.0,
                false,
                tag_col,
                f32::INFINITY,
            );
        }
        if let (Some(resp), Some(note)) = (h.response, a.note.as_deref()) {
            if !note.trim().is_empty() {
                resp.on_hover_text(note);
            }
        }
        if h.clicked && free {
            self.apps[i].selected = !self.apps[i].selected;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_startup(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
        k: usize,
    ) {
        let Some(it) = self.startup.as_ref().and_then(|s| s.get(k)).cloned() else {
            return;
        };
        let h = hit(ui, ctx, cv, list, rs, id, true);
        card(cv, rs, th, h.hovered);
        let x = rs.min.x + 20.0;
        let tw = rs.width() - 40.0 - 40.0 - 20.0;
        let name = clip_line(cv.p, &it.name, 14.0, tw);
        let sub = clip_line(cv.p, &format!("{}  ·  {}", it.scope, it.command), 12.0, tw);
        let nh = measure(cv.p, &name, 14.0, false, f32::INFINITY).y;
        let sh = measure(cv.p, &sub, 12.0, false, f32::INFINITY).y;
        let y = rs.center().y - (nh + 3.0 + sh) / 2.0;
        cv.text(
            pos2(x, y),
            Align::Min,
            &name,
            14.0,
            false,
            TEXT,
            f32::INFINITY,
        );
        cv.text(
            pos2(x, y + nh + 3.0),
            Align::Min,
            &sub,
            12.0,
            false,
            MUTED,
            f32::INFINITY,
        );
        let a = ctx.animate_bool_with_time(id.with("on"), it.enabled, 0.12);
        toggle(
            cv,
            pos2(rs.max.x - 40.0, rs.center().y),
            a,
            th.accent,
            h.hovered,
        );
        if h.clicked {
            self.toggle_startup(k);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_action(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        th: &Theme,
        cv: &Canvas,
        list: Rect,
        rs: Rect,
        id: Id,
        i: usize,
    ) {
        let h = hit(ui, ctx, cv, list, rs, id, false);
        card(cv, rs, th, h.hovered);
        let tool = i >= crate::toolkit::BASE;
        let (title, desc) = if tool {
            self.tk.text(i - crate::toolkit::BASE)
        } else {
            self.action_text(i)
        };
        let buttons = if tool {
            self.tool_buttons(cv.p, i - crate::toolkit::BASE)
        } else {
            self.action_buttons(cv.p, i)
        };
        let bw: f32 = buttons.iter().map(|b| b.3.x + 8.0).sum::<f32>() - 8.0;
        let tw = rs.width() - 40.0 - bw - 20.0;
        let t1 = text_h(cv.p, &title, 14.0, false, tw);
        let t2 = text_h(cv.p, &desc, 12.0, false, tw);
        // Centre the text block, so every row's text sits at the same level as its buttons.
        let y = (rs.center().y - (t1 + 3.0 + t2) / 2.0).round();
        cv.text(
            pos2(rs.min.x + 20.0, y),
            Align::Min,
            &title,
            14.0,
            false,
            TEXT,
            tw,
        );
        cv.text(
            pos2(rs.min.x + 20.0, y + t1 + 3.0),
            Align::Min,
            &desc,
            12.0,
            false,
            MUTED,
            tw,
        );
        let mut bx = rs.max.x - 20.0 - bw;
        for (k, (label, primary, enabled, size)) in buttons.iter().enumerate() {
            let r = Rect::from_min_size(pos2(bx, rs.center().y - size.y / 2.0), *size);
            let b = Btn {
                id: id.with(("b", k)),
                rect: r,
                label: label.as_str(),
                size: 14.0,
                primary: *primary,
                enabled: *enabled,
            };
            if button(ui, ctx, cv, list, b, th) {
                if tool {
                    self.tk.click(i - crate::toolkit::BASE, label.as_str());
                    self.invalidate();
                    bx += size.x + 8.0;
                    continue;
                }
                match label.as_str() {
                    "Import" => self.import_setup(),
                    "Export" => self.export_setup(),
                    "Update now" => self.update_now(),
                    "Release notes" | "Open download page" => self.maintenance(i, true),
                    _ => self.maintenance(i, false),
                }
            }
            bx += size.x + 8.0;
        }
        let working = if tool { self.tk.busy() } else { self.maint.busy[i] };
        if working {
            spinner(
                cv,
                pos2(rs.max.x - 20.0 - bw - 20.0, rs.center().y),
                7.0,
                ctx.input(|i| i.time),
                th.accent_text,
            );
        }
    }
}
