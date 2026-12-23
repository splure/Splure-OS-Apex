mod chrome;
mod finder;
mod home;
mod pages;
mod setup;
mod tamper;
mod widgets;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, pos2, vec2, Color32, Context, Id, Key, Order, Rect, Sense, TextureHandle,
};

use crate::background::Aurora;
use crate::data::Catalog;
use crate::engine::{AppMode, Engine, Event, Log, Snapshot, StartupItem};
use crate::gpu::Blur;
use crate::rpc::Rpc;
use crate::scrollfx::{text_h, Canvas, Scroll, Xf};
use crate::settings::Settings;
use crate::snow::Snow;
use crate::theme::{self, load_texture, Theme, BG, MUTED};
use widgets::{button, button_size, Btn};

pub const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
pub const TITLEBAR_H: f32 = 48.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    Tweaks,
    Debloat,
    Customize,
    Apps,
    Toolkit,
    Maintenance,
}

pub const PAGES: [Page; 7] = [
    Page::Home,
    Page::Tweaks,
    Page::Debloat,
    Page::Customize,
    Page::Apps,
    Page::Toolkit,
    Page::Maintenance,
];

impl Page {
    pub fn index(self) -> usize {
        PAGES.iter().position(|p| *p == self).unwrap_or(0)
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::Tweaks => "Tweaks",
            Page::Debloat => "Debloat",
            Page::Customize => "Customize",
            Page::Apps => "Apps",
            Page::Toolkit => "Toolkit",
            Page::Maintenance => "Maintenance",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Page::Home => theme::IC_HOME,
            Page::Tweaks => theme::IC_OPTIONS,
            Page::Debloat => theme::IC_DELETE,
            Page::Customize => theme::IC_BRUSH,
            Page::Apps => theme::IC_APPS,
            Page::Toolkit => theme::IC_CODE,
            Page::Maintenance => theme::IC_WRENCH,
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Page::Home => "",
            Page::Tweaks => "Performance, latency and privacy tweaks. Switches show what's applied on this PC right now.",
            Page::Debloat => "Remove or bring back Microsoft apps and AI features.",
            Page::Customize => "Theme, taskbar and Explorer settings.",
            Page::Apps => "Pick apps and install them silently with winget. Installed apps are marked.",
            Page::Toolkit => "Install the Splure OS playbook without AME Wizard, build a custom Windows ISO, and choose how Windows Update behaves.",
            Page::Maintenance => "Updates, restore points, and putting Splure's settings back after a big Windows update.",
        }
    }

    pub fn category(self) -> Option<&'static str> {
        match self {
            Page::Tweaks => Some("Tweaks"),
            Page::Debloat => Some("Debloat"),
            Page::Customize => Some("Customization"),
            _ => None,
        }
    }

    pub fn presence(self) -> &'static str {
        match self {
            Page::Home => "On the home screen",
            Page::Tweaks => "Applying performance tweaks",
            Page::Debloat => "Debloating Windows",
            Page::Customize => "Customizing Windows",
            Page::Apps => "Installing apps",
            Page::Toolkit => "Using the toolkit",
            Page::Maintenance => "Running maintenance",
        }
    }
}

/// Page switches replay the site's entrance motion at this multiple of its speed.
const PAGE_FX_SPEED: f32 = 2.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Item {
    Dash,
    Meter,
    Progress(usize),
    Banner,
    Presets,
    Activity,
    Link(usize),
    Group(usize),
    Tweak(usize),
    App(usize),
    Action(usize),
    Startup(usize),
    Note(usize),
}

pub struct Placed {
    pub rect: Rect,
    pub lag: f32,
    pub item: Item,
}

pub struct LayoutCache {
    page: Page,
    width: f32,
    ppp: f32,
    version: u64,
    items: Rc<Vec<Placed>>,
    groups: Rc<Vec<String>>,
    total: f32,
}

#[derive(Default, Clone)]
pub struct TweakState {
    pub on: bool,
    pub busy: bool,
    pub target: Option<bool>,
}

#[derive(Default, Clone)]
pub struct AppState {
    pub selected: bool,
    pub installed: bool,
    pub upgradable: bool,
    pub running: bool,
    pub status: String,
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum TweakFilter {
    #[default]
    All,
    Recommended,
    NotApplied,
    NeedsRestart,
}

#[derive(Clone, PartialEq, Default)]
pub enum AppFilter {
    #[default]
    All,
    Installed,
    Updates,
    Group(String),
}

pub struct ActivityEntry {
    pub verb: String,
    pub what: String,
    pub time: String,
}

enum Confirm {
    ApplyQueue,
    Batch(Vec<(usize, bool)>),
    Uninstall,
    RestartPc,
    Undo,
}

struct Dialog {
    body: String,
    action: Confirm,
}

#[derive(Default)]
pub struct AppsPane {
    pub loaded: bool,
    pub busy: bool,
    pub winget_ok: bool,
    pub status: String,
    pub log: Vec<String>,
    pub queue: (usize, usize),
}

#[derive(Default)]
pub struct MaintPane {
    pub log: Vec<String>,
    pub busy: [bool; 5],
    pub update_text: String,
    pub update_url: Option<String>,
    pub update_asset: Option<(String, String)>,
    pub quit: bool,
}

pub struct ApexApp {
    catalog: Catalog,
    engine: Engine,
    aurora: Aurora,
    snow: Snow,
    logo: Option<TextureHandle>,
    xmas_logo: Option<TextureHandle>,
    icons_ok: bool,
    page: Page,
    page_t0: f64,
    /// How fast the splure.cc entrance motion plays: 1.0 on launch, faster when switching pages.
    fx_speed: f32,
    /// When each heading on the current page started its wipe-in.
    revealed: HashMap<Id, f64>,
    fx_until: f64,
    scroll: Scroll,
    tweaks: Vec<TweakState>,
    detected: [bool; 3],
    tweak_status: [String; 3],
    restart_list: Vec<String>,
    queue: BTreeMap<usize, bool>,
    tweak_filter: [TweakFilter; 3],
    expanded: HashSet<usize>,
    batch_busy: bool,
    batch_result: (usize, usize, usize),
    undo: Vec<Snapshot>,
    undoing: bool,
    activity: Vec<ActivityEntry>,
    win_version: String,
    vitals: crate::vitals::Vitals,
    /// The Home page's big number, easing toward the real share of tweaks applied.
    tuned_shown: f32,
    /// Place in the background layer for the Home glow, below all panels.
    glow_slot: Option<egui::layers::ShapeIdx>,
    home_status: String,
    app_filter: AppFilter,
    show_log: bool,
    apps: Vec<AppState>,
    apps_pane: AppsPane,
    maint: MaintPane,
    tk: crate::toolkit::Toolkit,
    dialog: Option<Dialog>,
    tamper: Option<tamper::Tamper>,
    finder: finder::Finder,
    startup: Option<Vec<StartupItem>>,
    startup_loading: bool,
    blur: Option<Arc<Mutex<Blur>>>,
    xmas: bool,
    xm: f32,
    rpc: Rpc,
    rounded: bool,
    reduced: bool,
    anim_time: f64,
    layout_cache: Option<LayoutCache>,
    layout_version: u64,
    filter: String,
    focus_search: bool,
    focus: Option<usize>,
    settings: Settings,
    saved: Settings,
    in_season: bool,
    window_saved_at: f64,
}

fn slot(p: Page) -> Option<usize> {
    match p {
        Page::Tweaks => Some(0),
        Page::Debloat => Some(1),
        Page::Customize => Some(2),
        _ => None,
    }
}

impl ApexApp {
    pub fn new(ctx: &Context, gl: Option<&Arc<eframe::glow::Context>>) -> Self {
        let catalog = Catalog::load();
        let settings = Settings::load();
        let in_season = crate::settings::christmas_season(
            &catalog.config.christmas_start,
            &catalog.config.christmas_end,
        );
        let xmas = in_season && !settings.christmas_off;
        let rpc = Rpc::start(VERSION);
        rpc.set_page(Page::Home.presence());
        let update_text = if catalog.config.update_repo.trim().is_empty() {
            "Update checks are off (no \"updateRepo\" set in Data\\config.json).".to_string()
        } else {
            "Check GitHub for a newer toolkit release.".to_string()
        };
        let mut app = Self {
            engine: Engine::new(ctx),
            aurora: Aurora::new(ctx, gl),
            snow: Snow::new(),
            logo: load_texture(ctx, "logo", include_bytes!("../assets/splure.png")),
            xmas_logo: load_texture(ctx, "xmas-logo", include_bytes!("../assets/xmas-icon.png")),
            icons_ok: ctx.data(|d| d.get_temp::<bool>(Id::new("icons-ok")).unwrap_or(false)),
            page: Page::Home,
            page_t0: 0.0,
            fx_speed: 1.0,
            revealed: HashMap::new(),
            fx_until: 0.0,
            scroll: Scroll::new(),
            tweaks: vec![TweakState::default(); catalog.tweaks.len()],
            detected: [false; 3],
            tweak_status: Default::default(),
            restart_list: Vec::new(),
            queue: BTreeMap::new(),
            tweak_filter: Default::default(),
            expanded: HashSet::new(),
            batch_busy: false,
            batch_result: (0, 0, 0),
            undo: Vec::new(),
            undoing: false,
            activity: Vec::new(),
            win_version: crate::engine::system::windows_version(),
            vitals: crate::vitals::Vitals::new(),
            tuned_shown: 0.0,
            glow_slot: None,
            home_status: String::new(),
            app_filter: AppFilter::All,
            show_log: false,
            apps: vec![AppState::default(); catalog.apps.len()],
            apps_pane: AppsPane::default(),
            maint: MaintPane {
                update_text,
                ..Default::default()
            },
            tk: crate::toolkit::Toolkit::new(ctx),
            dialog: None,
            tamper: None,
            finder: finder::Finder::default(),
            startup: None,
            startup_loading: false,
            blur: gl
                .and_then(|gl| Blur::new(gl))
                .map(|b| Arc::new(Mutex::new(b))),
            xmas,
            xm: if xmas { 1.0 } else { 0.0 },
            in_season,
            window_saved_at: 0.0,
            rpc,
            rounded: false,
            reduced: !crate::win::animations_enabled(),
            anim_time: 0.0,
            layout_cache: None,
            layout_version: 0,
            filter: String::new(),
            focus_search: false,
            focus: None,
            saved: settings.clone(),
            settings: settings.clone(),
            catalog,
        };
        for p in [Page::Tweaks, Page::Debloat, Page::Customize] {
            app.refresh_tweaks(p);
        }
        app.go(PAGES[settings.page.min(PAGES.len() - 1)], -10.0);
        app
    }

    /// Seconds of entrance-motion time since the current page opened.
    fn fx_t(&self, now: f64) -> f32 {
        if self.reduced {
            1.0e3
        } else {
            ((now - self.page_t0) as f32 * self.fx_speed).max(0.0)
        }
    }

    /// Headline rise plus the silver sheen, which starts 0.5s in.
    fn rise(&self, fx_t: f32) -> crate::scrollfx::Rise {
        if self.reduced {
            return crate::scrollfx::Rise::done();
        }
        crate::scrollfx::Rise {
            t: fx_t,
            sheen: Some(fx_t - 0.5),
        }
    }

    /// Seconds of fx time since the heading `id` first came into view on this page.
    fn reveal(&mut self, id: Id, now: f64) -> f32 {
        if self.reduced {
            return 1.0e3;
        }
        let t0 = *self.revealed.entry(id).or_insert(now);
        self.fx_until = self.fx_until.max(t0 + 2.1 / self.fx_speed as f64);
        (now - t0) as f32 * self.fx_speed
    }

    fn invalidate(&mut self) {
        self.layout_version += 1;
    }

    fn go(&mut self, p: Page, now: f64) {
        if p == self.page {
            return;
        }
        self.page = p;
        self.scroll.reset();
        self.tuned_shown = 0.0;
        self.page_t0 = now;
        self.fx_speed = PAGE_FX_SPEED;
        self.revealed.clear();
        self.filter.clear();
        self.focus = None;
        self.invalidate();
        self.home_status.clear();
        self.rpc.set_page(p.presence());
        if let Some(s) = slot(p) {
            if !self.detected[s] {
                self.refresh_tweaks(p);
            }
        }
        if p == Page::Apps && !self.apps_pane.loaded {
            self.refresh_apps();
        }
        if p == Page::Toolkit {
            self.tk.refresh();
        }
        if p == Page::Maintenance && self.startup.is_none() && !self.startup_loading {
            self.startup_loading = true;
            self.engine.load_startup();
        }
    }

    fn tweak_indices(&self, p: Page) -> Vec<usize> {
        let Some(cat) = p.category() else {
            return vec![];
        };
        self.catalog
            .tweaks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.category.eq_ignore_ascii_case(cat))
            .map(|(i, _)| i)
            .collect()
    }

    fn refresh_tweaks(&mut self, p: Page) {
        let Some(s) = slot(p) else { return };
        let idx = self.tweak_indices(p);
        if idx.iter().any(|&i| self.tweaks[i].busy) {
            return;
        }
        self.detected[s] = true;
        self.tweak_status[s] = "Checking what's applied...".into();
        for &i in &idx {
            self.tweaks[i].busy = true;
        }
        self.engine.detect(
            idx.iter()
                .map(|&i| (i, self.catalog.tweaks[i].clone()))
                .collect(),
        );
    }

    fn refresh_apps(&mut self) {
        if self.apps_pane.busy {
            return;
        }
        self.apps_pane.loaded = true;
        self.apps_pane.busy = true;
        self.apps_pane.status = "Checking winget...".into();
        self.engine
            .refresh_apps(self.catalog.apps.iter().map(|a| a.id.clone()).collect());
    }

    fn toggle_tweak(&mut self, i: usize) {
        let t = &self.catalog.tweaks[i];
        let st = &self.tweaks[i];
        if st.busy || self.batch_busy {
            return;
        }
        if self.queue.remove(&i).is_some() {
            return;
        }
        if st.on && !t.can_revert {
            return;
        }
        let want = !st.on;
        if self.needs_tamper_off(i, want) {
            self.tamper = Some(tamper::Tamper::new(i));
            return;
        }
        self.queue.insert(i, want);
    }

    fn apply_queue(&mut self, confirmed: bool) {
        if self.queue.is_empty() || self.batch_busy {
            return;
        }
        let items: Vec<(usize, bool)> = self.queue.iter().map(|(i, w)| (*i, *w)).collect();
        if let Some(&(i, _)) = items.iter().find(|&&(i, w)| self.needs_tamper_off(i, w)) {
            self.queue.remove(&i);
            self.tamper = Some(tamper::Tamper::new(i));
            return;
        }
        if !confirmed {
            let notes = self.warnings(&items);
            if !notes.is_empty() {
                self.dialog = Some(Dialog {
                    body: format!(
                        "Before applying:\n\n{}\n\nApply {} change{}?",
                        notes.join("\n"),
                        items.len(),
                        if items.len() == 1 { "" } else { "s" }
                    ),
                    action: Confirm::ApplyQueue,
                });
                return;
            }
        }
        self.queue.clear();
        self.start_batch(items);
    }

    fn warnings(&self, items: &[(usize, bool)]) -> Vec<String> {
        let mut notes = vec![];
        for &(i, want) in items {
            let t = &self.catalog.tweaks[i];
            if !want {
                continue;
            }
            if let Some(w) = t.warning.as_deref().filter(|w| !w.trim().is_empty()) {
                notes.push(format!("- {}: {w}", t.name));
            }
            if !t.can_revert {
                notes.push(format!("- {} can't be switched back off.", t.name));
            }
        }
        notes
    }

    fn apply_set(&mut self, label: &str, ids: Vec<usize>) {
        if self.batch_busy {
            return;
        }
        let items: Vec<(usize, bool)> = ids
            .into_iter()
            .filter(|&i| !self.tweaks[i].on && !self.tweaks[i].busy)
            .map(|i| (i, true))
            .collect();
        if items.is_empty() {
            self.home_status = format!("{label}: everything is already applied.");
            return;
        }
        let mut names: Vec<String> = items
            .iter()
            .take(8)
            .map(|&(i, _)| format!("- {}", self.catalog.tweaks[i].name))
            .collect();
        if items.len() > 8 {
            names.push(format!("- and {} more", items.len() - 8));
        }
        let notes = self.warnings(&items);
        let mut body = format!(
            "{label}: apply {} change{}?\n\n{}",
            items.len(),
            if items.len() == 1 { "" } else { "s" },
            names.join("\n")
        );
        if !notes.is_empty() {
            body.push_str(&format!("\n\n{}", notes.join("\n")));
        }
        self.dialog = Some(Dialog {
            body,
            action: Confirm::Batch(items),
        });
    }

    fn start_batch(&mut self, items: Vec<(usize, bool)>) {
        if items.is_empty() {
            return;
        }
        self.batch_busy = true;
        for &(i, w) in &items {
            self.tweaks[i].busy = true;
            self.tweaks[i].target = Some(w);
        }
        self.batch_result = (0, 0, 0);
        let msg = format!(
            "Applying {} change{}...",
            items.len(),
            if items.len() == 1 { "" } else { "s" }
        );
        for s in self.tweak_status.iter_mut() {
            *s = msg.clone();
        }
        self.home_status = msg;
        self.engine.apply_batch(
            items
                .into_iter()
                .map(|(i, w)| (i, self.catalog.tweaks[i].clone(), w))
                .collect(),
        );
    }

    fn toggle_startup(&mut self, k: usize) {
        let Some(it) = self.startup.as_mut().and_then(|s| s.get_mut(k)) else {
            return;
        };
        let on = !it.enabled;
        let name = it.name.clone();
        match crate::engine::startup::set(it, on) {
            Ok(()) => self.log_activity(
                if on { "Enabled" } else { "Disabled" },
                &format!("{name} at startup"),
            ),
            Err(e) => self.maint_log(format!("{name}: {e}")),
        }
        self.invalidate();
    }

    fn undo_batch(&mut self, confirmed: bool) {
        if self.batch_busy || self.undo.is_empty() {
            return;
        }
        if !confirmed {
            let mut names: Vec<String> = self
                .undo
                .iter()
                .take(8)
                .map(|s| format!("- {}", self.catalog.tweaks[s.idx].name))
                .collect();
            if self.undo.len() > 8 {
                names.push(format!("- and {} more", self.undo.len() - 8));
            }
            self.dialog = Some(Dialog {
                body: format!(
                    "Put these back the way they were before the last batch?\n\n{}",
                    names.join("\n")
                ),
                action: Confirm::Undo,
            });
            return;
        }
        let snaps = std::mem::take(&mut self.undo);
        self.batch_busy = true;
        self.undoing = true;
        self.batch_result = (0, 0, 0);
        for s in &snaps {
            self.tweaks[s.idx].busy = true;
            self.tweaks[s.idx].target = Some(!s.want);
        }
        let msg = format!(
            "Undoing {} change{}...",
            snaps.len(),
            if snaps.len() == 1 { "" } else { "s" }
        );
        for s in self.tweak_status.iter_mut() {
            *s = msg.clone();
        }
        self.home_status = msg;
        self.invalidate();
        self.engine.undo(
            snaps
                .into_iter()
                .map(|s| (self.catalog.tweaks[s.idx].clone(), s))
                .collect(),
        );
    }

    fn recommended_off(&self) -> Vec<usize> {
        self.catalog
            .tweaks
            .iter()
            .enumerate()
            .filter(|(i, t)| t.on_by_default && !self.tweaks[*i].on)
            .map(|(i, _)| i)
            .collect()
    }

    fn preset_indices(&self, k: usize) -> Vec<usize> {
        let Some(p) = self.catalog.presets.get(k) else {
            return vec![];
        };
        self.catalog
            .tweaks
            .iter()
            .enumerate()
            .filter(|(_, t)| p.ids.iter().any(|id| id == &t.id))
            .map(|(i, _)| i)
            .collect()
    }

    fn log_activity(&mut self, verb: &str, what: &str) {
        self.activity.insert(
            0,
            ActivityEntry {
                verb: verb.to_string(),
                what: what.to_string(),
                time: crate::win::local_hms()[..5].to_string(),
            },
        );
        self.activity.truncate(5);
        self.invalidate();
    }

    fn tweak_slot(&self, i: usize) -> Option<usize> {
        let cat = &self.catalog.tweaks[i].category;
        [Page::Tweaks, Page::Debloat, Page::Customize]
            .iter()
            .position(|p| p.category().is_some_and(|c| c.eq_ignore_ascii_case(cat)))
    }

    fn run_apps(&mut self, mode: AppMode, confirmed: bool) {
        if self.apps_pane.busy {
            return;
        }
        let picked: Vec<usize> = self
            .apps
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                a.selected
                    && match mode {
                        AppMode::Install => !a.installed,
                        AppMode::Uninstall => a.installed,
                        AppMode::Upgrade => a.installed && a.upgradable,
                    }
            })
            .map(|(i, _)| i)
            .collect();
        if picked.is_empty() {
            self.apps_pane.status = match mode {
                AppMode::Install => "Nothing to install. Select apps that aren't installed yet.",
                AppMode::Uninstall => "Select installed apps to uninstall.",
                AppMode::Upgrade => "None of the selected apps have updates.",
            }
            .into();
            return;
        }
        if mode == AppMode::Uninstall && !confirmed {
            let names: Vec<String> = picked
                .iter()
                .map(|&i| format!("- {}", self.catalog.apps[i].name))
                .collect();
            self.dialog = Some(Dialog {
                body: format!("Uninstall:\n\n{}", names.join("\n")),
                action: Confirm::Uninstall,
            });
            return;
        }
        self.apps_pane.busy = true;
        self.apps_pane.queue = (0, picked.len());
        self.engine.run_apps(
            picked
                .iter()
                .map(|&i| (i, self.catalog.apps[i].clone()))
                .collect(),
            mode,
        );
    }

    fn counts(&self, mode: AppMode) -> usize {
        self.apps
            .iter()
            .filter(|a| {
                a.selected
                    && match mode {
                        AppMode::Install => !a.installed,
                        AppMode::Uninstall => a.installed,
                        AppMode::Upgrade => a.installed && a.upgradable,
                    }
            })
            .count()
    }

    fn update_now(&mut self) {
        if self.maint.busy[0] || self.any_busy() {
            return;
        }
        let Some((tag, asset)) = self.maint.update_asset.clone() else {
            return;
        };
        self.maint.busy[0] = true;
        self.maint.update_text = format!("Downloading {tag}...");
        self.invalidate();
        self.engine.self_update(asset);
    }

    fn maintenance(&mut self, action: usize, url: bool) {
        if url {
            if let Some(u) = &self.maint.update_url {
                let _ = open_url(u);
            }
            return;
        }
        if self.maint.busy[action] {
            return;
        }
        self.maint.busy[action] = true;
        match action {
            0 => {
                self.maint.update_text = "Checking...".into();
                self.invalidate();
                self.engine.check_update(
                    self.catalog.config.update_repo.trim().to_string(),
                    VERSION.to_string(),
                );
            }
            1 => self.engine.reapply_defaults(
                self.catalog
                    .tweaks
                    .iter()
                    .filter(|t| t.on_by_default)
                    .cloned()
                    .collect(),
                1,
            ),
            2 => self.engine.restore_point(2),
            _ => self.engine.restart_explorer(3),
        }
    }

    fn handle_events(&mut self, now: f64) {
        for e in self.engine.poll() {
            match e {
                Event::Detected { idx, on } => {
                    self.tweaks[idx] = TweakState {
                        on,
                        ..Default::default()
                    };
                    self.update_tweak_summary(idx);
                    self.invalidate();
                }
                Event::TweakDone {
                    idx,
                    want,
                    on,
                    error,
                } => {
                    self.tweaks[idx] = TweakState {
                        on,
                        ..Default::default()
                    };
                    let t = &self.catalog.tweaks[idx];
                    let msg = match &error {
                        Some(e) => format!("Failed: {}: {e}", t.name),
                        None if on == want => format!(
                            "{}: {}",
                            if want { "Applied" } else { "Reverted" },
                            t.name
                        ),
                        None => format!(
                            "{} ran, but the change didn't stick. Windows may be blocking it on this build.",
                            t.name
                        ),
                    };
                    let name = t.name.clone();
                    match (&error, on == want) {
                        (Some(_), _) => self.batch_result.2 += 1,
                        (None, true) => self.batch_result.0 += 1,
                        (None, false) => self.batch_result.1 += 1,
                    }
                    let restart = error.is_none() && t.requires_restart && on == want;
                    if restart && !self.restart_list.contains(&name) {
                        self.restart_list.push(name.clone());
                    }
                    if let Some(s) = self.tweak_slot(idx) {
                        self.tweak_status[s] = msg;
                    }
                    if error.is_none() && on == want {
                        self.log_activity(if want { "Applied" } else { "Reverted" }, &name);
                    }
                }
                Event::Backup(b) => {
                    if !b.is_empty() {
                        self.undo = b;
                    }
                }
                Event::BatchDone => {
                    self.batch_busy = false;
                    let (ok, stuck, failed) = self.batch_result;
                    let (verb, done) = if std::mem::take(&mut self.undoing) {
                        ("Undid", "undone")
                    } else {
                        ("Applied", "applied")
                    };
                    let msg = if stuck == 0 && failed == 0 {
                        format!("{verb} {ok} change{}.", if ok == 1 { "" } else { "s" })
                    } else {
                        let mut parts = vec![format!("{ok} {done}")];
                        if stuck > 0 {
                            parts.push(format!(
                                "{stuck} didn't stick (Windows may be blocking {})",
                                if stuck == 1 { "it" } else { "them" }
                            ));
                        }
                        if failed > 0 {
                            parts.push(format!("{failed} failed"));
                        }
                        format!("{}.", parts.join(", "))
                    };
                    for s in self.tweak_status.iter_mut() {
                        *s = msg.clone();
                    }
                    self.home_status = msg;
                    self.invalidate();
                }
                Event::Restart(r) => {
                    self.home_status = match r {
                        Ok(()) => "Restarting in 5 seconds...".into(),
                        Err(e) => format!("Couldn't restart: {e}"),
                    };
                }
                Event::WingetState(r) => {
                    self.apps_pane.busy = false;
                    match r {
                        Ok((ids, upgradable)) => {
                            self.apps_pane.winget_ok = true;
                            for (i, a) in self.catalog.apps.iter().enumerate() {
                                let id = a.id.to_ascii_lowercase();
                                self.apps[i].installed = ids.contains(&id);
                                self.apps[i].upgradable = upgradable.contains(&id);
                            }
                            let n = self.apps.iter().filter(|a| a.installed).count();
                            self.apps_pane.status =
                                format!("{n} of {} already installed.", self.apps.len());
                        }
                        Err(e) => {
                            self.apps_pane.winget_ok = !e.starts_with("winget isn't");
                            self.apps_pane.status = if self.apps_pane.winget_ok {
                                format!("Couldn't read installed apps: {e}")
                            } else {
                                e
                            };
                        }
                    }
                }
                Event::AppStarted { idx, mode } => {
                    self.apps_pane.queue.0 += 1;
                    let (k, n) = self.apps_pane.queue;
                    let verb = match mode {
                        AppMode::Install => "Installing",
                        AppMode::Uninstall => "Uninstalling",
                        AppMode::Upgrade => "Updating",
                    };
                    self.apps[idx].status = format!("{verb}...");
                    self.apps[idx].running = true;
                    self.apps_pane.status =
                        format!("{verb} {} ({k}/{n})...", self.catalog.apps[idx].name);
                }
                Event::AppDone { idx, mode, error } => {
                    let name = self.catalog.apps[idx].name.clone();
                    let a = &mut self.apps[idx];
                    a.running = false;
                    match error {
                        None => {
                            a.installed = mode != AppMode::Uninstall;
                            a.selected = false;
                            if mode == AppMode::Upgrade {
                                a.upgradable = false;
                            }
                            a.status = match mode {
                                AppMode::Install => "Done",
                                AppMode::Uninstall => "Removed",
                                AppMode::Upgrade => "Updated",
                            }
                            .into();
                            let verb = match mode {
                                AppMode::Install => "Installed",
                                AppMode::Uninstall => "Uninstalled",
                                AppMode::Upgrade => "Updated",
                            };
                            self.log_activity(verb, &name);
                        }
                        Some(e) => {
                            a.status =
                                format!("Failed ({})", e.split(':').next().unwrap_or("error"));
                        }
                    }
                }
                Event::UpdatingWinget => {
                    self.apps_pane.status = "Updating winget first (about 300 MB)...".into();
                }
                Event::Offline => {
                    self.apps_pane.busy = false;
                    self.apps_pane.status = "No internet connection. Connect and try again.".into();
                }
                Event::AppsFinished { done, failed } => {
                    self.apps_pane.busy = false;
                    self.apps_pane.status = if failed == 0 {
                        format!("All {done} done.")
                    } else {
                        format!("{done} done, {failed} failed. See log.")
                    };
                }
                Event::Log(Log::Apps, s) => self.apps_pane.log.push(s),
                Event::Log(Log::Maintenance, s) => {
                    if s == "Restore point created." {
                        self.log_activity("Created", "restore point");
                    }
                    self.maint
                        .log
                        .push(format!("[{}] {s}", crate::win::local_hms()));
                }
                Event::Update(r) => {
                    self.maint.busy[0] = false;
                    self.maint.update_text = match r {
                        Ok(Some((tag, url, asset))) => {
                            self.maint.update_url = Some(url);
                            self.maint.update_asset = asset.map(|a| (tag.clone(), a));
                            format!("{tag} is available.")
                        }
                        Ok(None) => "You're on the latest version.".into(),
                        Err(e) => e,
                    };
                    self.invalidate();
                }
                Event::Updated(r) => match r {
                    Ok(()) => {
                        self.maint.update_text = "Updated. Restarting...".into();
                        self.maint.quit = true;
                    }
                    Err(e) => {
                        self.maint.busy[0] = false;
                        self.maint.update_text = e;
                        self.invalidate();
                    }
                },
                Event::MaintFinished(slot) => self.maint.busy[slot] = false,
                Event::Startup(items) => {
                    self.startup = Some(items);
                    self.startup_loading = false;
                    self.invalidate();
                }
                Event::SetupSaved(r) => self.setup_saved(r),
                Event::SetupLoaded(r) => self.setup_loaded(r, now),
            }
        }
    }

    fn update_tweak_summary(&mut self, idx: usize) {
        let Some(s) = self.tweak_slot(idx) else {
            return;
        };
        let page = [Page::Tweaks, Page::Debloat, Page::Customize][s];
        let ids = self.tweak_indices(page);
        if ids.iter().any(|&i| self.tweaks[i].busy) {
            return;
        }
        let on = ids.iter().filter(|&&i| self.tweaks[i].on).count();
        self.tweak_status[s] = format!("{on} of {} applied.", ids.len());
    }

    fn shortcuts(&mut self, ctx: &Context, now: f64) {
        let (ctrl, shift, digit, tab, find) = ctx.input(|i| {
            let digit = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
            ]
            .iter()
            .position(|k| i.key_pressed(*k));
            (
                i.modifiers.command,
                i.modifiers.shift,
                digit,
                i.key_pressed(Key::Tab),
                i.key_pressed(Key::F),
            )
        });
        if ctrl {
            if let Some(d) = digit {
                self.go(PAGES[d], now);
            }
            if tab {
                let n = PAGES.len();
                let i = self.page.index();
                self.go(
                    PAGES[if shift { (i + n - 1) % n } else { (i + 1) % n }],
                    now,
                );
            }
            if find
                && matches!(
                    self.page,
                    Page::Tweaks | Page::Debloat | Page::Customize | Page::Apps
                )
            {
                self.focus_search = true;
            }
        }
    }

    fn track_window(&mut self, ctx: &Context) {
        let (outer, inner, maximized, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.outer_rect,
                v.inner_rect,
                v.maximized.unwrap_or(false),
                v.minimized.unwrap_or(false),
            )
        });
        if minimized {
            return;
        }
        let mut w = self.settings.window.unwrap_or_default();
        w.maximized = maximized;
        if !maximized {
            if let (Some(o), Some(i)) = (outer, inner) {
                w.x = o.min.x;
                w.y = o.min.y;
                w.w = i.width();
                w.h = i.height();
            }
        }
        if w.w > 0.0 {
            self.settings.window = Some(w);
        }
    }

    fn persist(&mut self) {
        if self.settings != self.saved {
            self.settings.save();
            self.saved = self.settings.clone();
        }
    }

    fn any_busy(&self) -> bool {
        self.tweaks.iter().any(|t| t.busy)
            || self.batch_busy
            || self.apps_pane.busy
            || self.maint.busy.iter().any(|b| *b)
    }

    fn dialog(&mut self, ctx: &Context, th: &Theme) {
        let Some(d) = &self.dialog else { return };
        let screen = ctx.screen_rect();
        let body = d.body.clone();
        let mut result = None;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            result = Some(false);
        }
        if ctx.input(|i| i.key_pressed(Key::Enter)) {
            result = Some(true);
        }
        egui::Area::new(Id::new("dialog"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let _ = ui.interact(screen, Id::new("dialog-block"), Sense::click_and_drag());
                let p = ui.painter().clone();
                p.rect_filled(screen, 0.0, Color32::from_black_alpha(140));
                let w = 440.0f32.min(screen.width() - 48.0);
                let bw = w - 48.0;
                let title_h = text_h(&p, "Splure OS Apex", 18.0, true, bw);
                let body_h = text_h(&p, &body, 14.0, false, bw);
                let h = 24.0 + title_h + 12.0 + body_h + 24.0 + 40.0 + 24.0;
                let r = Rect::from_center_size(screen.center(), vec2(w, h));
                p.rect_filled(r, th.radius.max(8.0), Color32::from_rgb(12, 15, 21));
                p.rect_stroke(
                    r,
                    th.radius.max(8.0),
                    egui::Stroke::new(1.0_f32, theme::border()),
                );
                let cv = Canvas {
                    p: &p,
                    xf: Xf::identity(),
                };
                cv.text(
                    r.min + vec2(24.0, 24.0),
                    egui::Align::Min,
                    "Splure OS Apex",
                    18.0,
                    true,
                    Color32::WHITE,
                    bw,
                );
                cv.text(
                    r.min + vec2(24.0, 24.0 + title_h + 12.0),
                    egui::Align::Min,
                    &body,
                    14.0,
                    false,
                    MUTED,
                    bw,
                );
                let pad = vec2(18.0, 11.0);
                let ok = button_size(&p, "Continue", 14.0, pad);
                let no = button_size(&p, "Cancel", 14.0, pad);
                let y = r.max.y - 24.0 - ok.y;
                let ok_r = Rect::from_min_size(pos2(r.max.x - 24.0 - ok.x, y), ok);
                let no_r = Rect::from_min_size(pos2(ok_r.min.x - 8.0 - no.x, y), no);
                let b = |id: &'static str, rect: Rect, label: &'static str, primary: bool| Btn {
                    id: Id::new(("dlg", id)),
                    rect,
                    label,
                    size: 14.0,
                    primary,
                    enabled: true,
                };
                if button(ui, ctx, &cv, screen, b("no", no_r, "Cancel", false), th) {
                    result = Some(false);
                }
                if button(ui, ctx, &cv, screen, b("ok", ok_r, "Continue", true), th) {
                    result = Some(true);
                }
            });
        match result {
            Some(true) => {
                if let Some(d) = self.dialog.take() {
                    match d.action {
                        Confirm::ApplyQueue => self.apply_queue(true),
                        Confirm::Batch(items) => self.start_batch(items),
                        Confirm::Uninstall => self.run_apps(AppMode::Uninstall, true),
                        Confirm::RestartPc => self.engine.restart_pc(),
                        Confirm::Undo => self.undo_batch(true),
                    }
                }
            }
            Some(false) => self.dialog = None,
            None => {}
        }
    }
}

pub fn open_url(url: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
    }
}

impl eframe::App for ApexApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist();
    }

    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        if !self.rounded {
            self.rounded = crate::win::round_corners(frame);
        }
        self.handle_events(ctx.input(|i| i.time));
        for line in self.tk.drain() {
            self.maint_log(line);
        }
        if self.tk.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.maint.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.05)));
        let target = if self.xmas { 1.0 } else { 0.0 };
        self.xm += (target - self.xm) * (1.0 - (-dt * 6.0).exp());
        if (self.xm - target).abs() < 0.002 {
            self.xm = target;
        }
        let th = Theme::new(self.xm);
        let screen = ctx.screen_rect();
        if !self.reduced {
            self.anim_time += dt as f64;
        }

        if self.page == Page::Home {
            self.vitals.tick(now);
        }

        self.aurora.reserve(ctx);
        self.glow_slot = Some(
            ctx.layer_painter(egui::LayerId::background())
                .add(egui::Shape::Noop),
        );
        if self.dialog.is_none() && self.tamper.is_none() {
            self.shortcuts(ctx, now);
        }

        self.resize_edges(ctx);
        egui::TopBottomPanel::top("titlebar")
            .exact_height(TITLEBAR_H)
            .show_separator_line(false)
            .frame(egui::Frame::none())
            .show(ctx, |ui| self.titlebar(ui, ctx, &th, now));

        let mut goto = None;
        egui::SidePanel::left("nav")
            .exact_width(240.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::none())
            .show(ctx, |ui| goto = self.sidebar(ui, ctx, &th));
        if let Some(p) = goto {
            self.go(p, now);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                if let Some(p) = self.content(ui, ctx, &th, dt, now) {
                    self.go(p, now);
                }
            });

        self.aurora.paint(
            ctx,
            screen,
            self.page.index() as f32 * 0.5,
            self.xm,
            self.anim_time,
            widgets::take_cards(),
        );

        self.dialog(ctx, &th);
        self.tamper(ctx, &th, now);

        self.track_window(ctx);
        self.settings.page = self.page.index();
        if self.in_season {
            self.settings.christmas_off = !self.xmas;
        }
        if self.settings != self.saved && now - self.window_saved_at > 0.5 {
            self.persist();
            self.window_saved_at = now;
        }

        let snow = if self.reduced { 0.0 } else { self.xm };
        self.snow.paint(ctx, screen, dt, snow);

        let (minimized, focused) = ctx.input(|i| {
            (
                i.viewport().minimized.unwrap_or(false),
                i.viewport().focused.unwrap_or(true),
            )
        });
        let busy = self.any_busy();
        let settling = self.scroll.moving()
            || (self.xm > 0.0 && self.xm < 1.0)
            || now - self.page_t0 < 3.0 / self.fx_speed as f64
            || now < self.fx_until;
        if minimized {
            return;
        }
        if self.reduced && !settling && !busy {
            // No animation, but the Home readings stay current.
            if self.page == Page::Home {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(crate::vitals::STEP));
            }
            return;
        }
        if focused || settling {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}
