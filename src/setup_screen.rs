//! The full-screen "Splure OS" screen shown while the ISO's first sign-in install runs.
//! It only displays progress: the install is a separate process, so this window can be
//! closed (Alt+F4) or hang without stopping it.
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Align2, Color32, Context, Mesh, Pos2, Rect, Shape};

use crate::playbook_run::{setup_dir, Progress};
use crate::scrollfx::font;
use crate::theme::{self, MUTED, RED, TEXT};

const DARK: Color32 = Color32::from_rgb(7, 7, 9);
const GLOW: Color32 = Color32::from_rgb(38, 41, 50);

/// Follows the install process through its progress file.
struct Watch {
    child: Child,
    file: PathBuf,
    p: Progress,
    code: i32,
}

struct Screen {
    watch: Arc<Mutex<Watch>>,
    p: Progress,
    read_at: Instant,
    shown: f32,
    t0: Instant,
}

/// Starts the install and shows its progress. Returns the install's exit code, or 1 if the
/// screen was closed first (the install then carries on alone and cleans up after itself).
pub fn run(args: &[String]) -> i32 {
    let file = setup_dir().join("progress.json");
    let _ = std::fs::remove_file(&file);
    let Ok(me) = std::env::current_exe() else { return 1 };
    let start = || {
        let mut c = Command::new(&me);
        c.args(&args[1..]).env("APEX_HEADLESS", "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c.spawn()
    };
    let Ok(child) = start() else { return 1 };
    let watch = Arc::new(Mutex::new(Watch { child, file, p: Progress::default(), code: 1 }));
    let shared = watch.clone();
    let mut viewport = egui::ViewportBuilder::default().with_title("Splure OS setup").with_fullscreen(true).with_decorations(false);
    if let Some(icon) = crate::app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    // egui needs OpenGL 2. Without a graphics driver (a VM before its guest tools, a fresh PC)
    // Windows only has 1.1, and the install would run with nothing on screen.
    let shown = catch_unwind(AssertUnwindSafe(|| eframe::run_native(
        "Splure OS setup",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            let now = Instant::now();
            Ok(Box::new(Screen { watch: shared, p: Progress::default(), read_at: now, shown: 0.0, t0: now }))
        }),
    )));
    let why = match shown {
        Ok(Ok(())) => None,
        Ok(Err(e)) => Some(e.to_string()),
        Err(_) => Some("the graphics driver failed".into()),
    };
    if let Some(why) = why {
        log(&format!("Using the basic setup screen: {}", why.chars().take(120).collect::<String>()));
        #[cfg(windows)]
        crate::basic_screen::run(|| lock(&watch).poll());
    }
    let code = lock(&watch).code;
    code
}

fn log(line: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(setup_dir().join("install.log")) {
        let _ = writeln!(f, "{line}");
    }
}

fn lock(w: &Mutex<Watch>) -> MutexGuard<'_, Watch> {
    w.lock().unwrap_or_else(|e| e.into_inner())
}

/// The line under the title.
pub fn status_line(p: &Progress) -> &str {
    match (p.ended, &p.error) {
        (true, Some(_)) => "Setup couldn't finish",
        (true, None) => "All done. Windows is restarting.",
        _ if p.stage.is_empty() => "Getting ready",
        _ => p.stage.as_str(),
    }
}

impl Watch {
    fn poll(&mut self) -> Progress {
        if self.p.ended {
            return self.p.clone();
        }
        // Check for exit before reading, so a final progress update is never missed.
        let exited = self.child.try_wait().ok().flatten();
        if let Some(p) = Progress::load(&self.file) {
            self.p = p;
        }
        if let Some(st) = exited {
            self.code = st.code().unwrap_or(1);
            if !self.p.ended {
                self.p.ended = true;
                self.p.error = Some("The installer stopped unexpectedly. It continues the next time you sign in.".into());
            }
        }
        self.p.clone()
    }
}

impl Screen {
    fn refresh(&mut self) {
        if self.read_at.elapsed() >= Duration::from_millis(250) {
            self.read_at = Instant::now();
            self.p = lock(&self.watch).poll();
        }
    }
}

/// A soft round glow. Every vertex colour is opaque, so nothing can add up to white.
fn glow(center: Pos2, radius: f32) -> Shape {
    const RINGS: u32 = 24;
    const SEGS: u32 = 72;
    let mut m = Mesh::default();
    for r in 0..=RINGS {
        let k = r as f32 / RINGS as f32;
        let fall = (1.0 - k * k).powi(2);
        let col = theme::mix(DARK, GLOW, fall);
        for s in 0..SEGS {
            let a = s as f32 / SEGS as f32 * std::f32::consts::TAU;
            m.colored_vertex(center + vec2(a.cos(), a.sin()) * radius * k, col);
        }
    }
    for r in 0..RINGS {
        for s in 0..SEGS {
            let (a, b) = (r * SEGS + s, r * SEGS + (s + 1) % SEGS);
            m.add_triangle(a, b, a + SEGS);
            m.add_triangle(b, b + SEGS, a + SEGS);
        }
    }
    Shape::mesh(m)
}

impl eframe::App for Screen {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.refresh();
        let p = &self.p;
        self.shown += (p.fraction.clamp(0.0, 1.0) - self.shown) * 0.12;
        let t = self.t0.elapsed().as_secs_f32();

        egui::CentralPanel::default().frame(egui::Frame::none().fill(DARK)).show(ctx, |ui| {
            let r = ui.max_rect();
            let painter = ui.painter();
            let mid = r.center();
            let drift = vec2((t * 0.15).sin() * r.width() * 0.06, (t * 0.11).cos() * r.height() * 0.04);
            painter.add(glow(mid + drift, r.height() * 0.75));

            painter.text(pos2(mid.x, mid.y - 70.0), Align2::CENTER_CENTER, "Splure OS", font(46.0, true), TEXT);
            let line = status_line(p);
            let col = if p.error.is_some() { RED } else { TEXT };
            painter.text(pos2(mid.x, mid.y - 18.0), Align2::CENTER_CENTER, line, font(18.0, false), col);

            if let Some(why) = &p.error {
                let why: String = why.chars().take(400).collect();
                let g = painter.layout(why, font(14.0, false), MUTED, (r.width() * 0.6).min(620.0));
                let y = mid.y + 20.0;
                let h = g.size().y;
                painter.galley(pos2(mid.x - g.size().x / 2.0, y), g, MUTED);
                painter.text(pos2(mid.x, y + h + 10.0), Align2::CENTER_TOP, "Details: C:\\ProgramData\\SplureOSApex\\install.log", font(13.0, false), MUTED);
                let btn = Rect::from_center_size(pos2(mid.x, y + h + 66.0), vec2(120.0, 36.0));
                let resp = ui.interact(btn, egui::Id::new("close"), egui::Sense::click());
                painter.rect_filled(btn, 6.0, Color32::from_gray(if resp.hovered() { 62 } else { 46 }));
                painter.text(btn.center(), Align2::CENTER_CENTER, "Close", font(14.0, false), TEXT);
                if resp.clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            } else {
                let w = (r.width() * 0.28).clamp(260.0, 520.0);
                let bar = Rect::from_center_size(pos2(mid.x, mid.y + 40.0), vec2(w, 4.0));
                painter.rect_filled(bar, 2.0, Color32::from_gray(58));
                // A dim light runs along the empty track, so long steps don't look frozen.
                let sx = bar.min.x + (t * 0.4).fract() * (w - 40.0);
                painter.rect_filled(Rect::from_min_size(pos2(sx, bar.min.y), vec2(40.0, 4.0)), 2.0, Color32::from_gray(96));
                painter.rect_filled(Rect::from_min_size(bar.min, vec2(w * self.shown, 4.0)), 2.0, TEXT);
                painter.text(pos2(mid.x, mid.y + 60.0), Align2::CENTER_TOP, format!("{}%", (self.shown * 100.0).round() as u32), font(14.0, false), MUTED);
                painter.text(pos2(mid.x, r.max.y - 44.0), Align2::CENTER_CENTER, "Please don't turn off the PC. This can take a while.", font(14.0, false), MUTED);
            }
        });
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}
