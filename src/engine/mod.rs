pub mod process;
pub mod registry;
pub mod startup;
pub mod system;
pub mod tweaks;

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::Context;

use crate::data::{AppEntry, Tweak};
pub use startup::StartupItem;
pub use system::AppMode;
pub use tweaks::Snapshot;

pub enum Event {
    Detected {
        idx: usize,
        on: bool,
    },
    TweakDone {
        idx: usize,
        want: bool,
        on: bool,
        error: Option<String>,
    },
    BatchDone,
    Backup(Vec<Snapshot>),
    WingetState(Result<(HashSet<String>, HashSet<String>), String>),
    AppStarted {
        idx: usize,
        mode: AppMode,
    },
    AppDone {
        idx: usize,
        mode: AppMode,
        error: Option<String>,
    },
    Restart(Result<(), String>),
    UpdatingWinget,
    Offline,
    AppsFinished {
        done: usize,
        failed: usize,
    },
    Log(Log, String),
    Update(Result<Option<(String, String, Option<String>)>, String>),
    Updated(Result<(), String>),
    MaintFinished(usize),
    Startup(Vec<StartupItem>),
    SetupSaved(Result<Option<String>, String>),
    SetupLoaded(Result<Option<String>, String>),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Log {
    Apps,
    Maintenance,
}

#[derive(Clone)]
struct Out {
    tx: Sender<Event>,
    ctx: Context,
}

impl Out {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }
}

pub struct Engine {
    out: Out,
    rx: Receiver<Event>,
}

impl Engine {
    pub fn new(ctx: &Context) -> Self {
        let (tx, rx) = channel();
        Self {
            out: Out {
                tx,
                ctx: ctx.clone(),
            },
            rx,
        }
    }

    pub fn poll(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }

    fn spawn(&self, f: impl FnOnce(Out) + Send + 'static) {
        let out = self.out.clone();
        std::thread::spawn(move || f(out));
    }

    pub fn detect(&self, items: Vec<(usize, Tweak)>) {
        for (idx, t) in items {
            self.spawn(move |out| {
                let on = tweaks::detect(&t);
                out.send(Event::Detected { idx, on });
            });
        }
    }

    pub fn refresh_apps(&self, ids: Vec<String>) {
        self.spawn(move |out| {
            let r = if system::winget_available() {
                system::installed_ids().map(|installed| (installed, system::upgradable(&ids)))
            } else {
                Err("winget isn't available. Install \"App Installer\" from the Microsoft Store, then press Refresh.".into())
            };
            out.send(Event::WingetState(r));
        });
    }

    pub fn run_apps(&self, picked: Vec<(usize, AppEntry)>, mode: AppMode) {
        self.spawn(move |out| {
            if mode != AppMode::Uninstall && !system::online() {
                out.send(Event::Log(Log::Apps, "> no internet connection".into()));
                out.send(Event::Offline);
                return;
            }
            if mode != AppMode::Uninstall && system::winget_outdated() {
                out.send(Event::UpdatingWinget);
                out.send(Event::Log(Log::Apps, "> updating winget (this one is too old), about 300 MB".into()));
                let line = match system::update_winget() {
                    Ok(()) => "  ok".into(),
                    Err(e) => format!("  couldn't update winget: {e}. Trying with the old one"),
                };
                out.send(Event::Log(Log::Apps, line));
            }
            let (mut done, mut failed) = (0, 0);
            for (idx, app) in picked {
                out.send(Event::AppStarted { idx, mode });
                out.send(Event::Log(
                    Log::Apps,
                    format!("> winget {} {}", mode.verb(), app.id),
                ));
                let error = system::winget(mode, &app).err();
                match &error {
                    None => {
                        done += 1;
                        out.send(Event::Log(Log::Apps, "  ok".into()));
                    }
                    Some(e) => {
                        failed += 1;
                        out.send(Event::Log(Log::Apps, format!("  failed {e}")));
                    }
                }
                out.send(Event::AppDone { idx, mode, error });
            }
            out.send(Event::AppsFinished { done, failed });
        });
    }

    pub fn apply_batch(&self, items: Vec<(usize, Tweak, bool)>) {
        self.spawn(move |out| {
            let mut explorer = false;
            let mut online = None;
            let mut backup = vec![];
            for (idx, t, want) in items {
                let offline =
                    tweaks::needs_network(&t, want) && !*online.get_or_insert_with(system::online);
                let snap = tweaks::snapshot(idx, &t, want);
                let error = if offline {
                    Some("No internet connection. Connect and try again.".to_string())
                } else {
                    tweaks::set(&t, want, false, &mut |_| {}).err()
                };
                let on = settle(&t, want, &error);
                if error.is_none() {
                    explorer |= t.restart_explorer;
                    backup.push(snap);
                }
                out.send(Event::TweakDone {
                    idx,
                    want,
                    on,
                    error,
                });
            }
            if explorer {
                tweaks::restart_explorer();
            }
            out.send(Event::Backup(backup));
            out.send(Event::BatchDone);
        });
    }

    pub fn undo(&self, items: Vec<(Tweak, Snapshot)>) {
        self.spawn(move |out| {
            let mut explorer = false;
            for (t, snap) in items {
                let want = !snap.want;
                let error = tweaks::restore(&t, &snap).err();
                let on = settle(&t, want, &error);
                if error.is_none() {
                    explorer |= t.restart_explorer;
                }
                out.send(Event::TweakDone {
                    idx: snap.idx,
                    want,
                    on,
                    error,
                });
            }
            if explorer {
                tweaks::restart_explorer();
            }
            out.send(Event::BatchDone);
        });
    }

    pub fn self_update(&self, asset: String) {
        self.spawn(move |out| out.send(Event::Updated(system::self_update(&asset))));
    }

    pub fn load_startup(&self) {
        self.spawn(|out| out.send(Event::Startup(startup::list())));
    }

    pub fn save_setup(&self, json: String) {
        self.spawn(move |out| out.send(Event::SetupSaved(system::save_setup(&json))));
    }

    pub fn load_setup(&self) {
        self.spawn(|out| out.send(Event::SetupLoaded(system::load_setup())));
    }

    pub fn restart_pc(&self) {
        self.spawn(|out| out.send(Event::Restart(system::restart_pc())));
    }

    pub fn check_update(&self, repo: String, current: String) {
        self.spawn(move |out| {
            let r = system::latest_release(&repo).map(|rel| {
                system::is_newer(&rel.tag, &current).then_some((rel.tag, rel.url, rel.asset))
            });
            out.send(Event::Update(r));
        });
    }

    pub fn reapply_defaults(&self, defaults: Vec<Tweak>, slot: usize) {
        self.spawn(move |out| {
            let log = |s: String| out.send(Event::Log(Log::Maintenance, s));
            log(format!("Checking {} default tweaks...", defaults.len()));
            let handles: Vec<_> = defaults
                .into_iter()
                .map(|t| {
                    std::thread::spawn(move || {
                        let on = tweaks::detect(&t);
                        (t, on)
                    })
                })
                .collect();
            let missing: Vec<Tweak> = handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .filter(|(_, on)| !on)
                .map(|(t, _)| t)
                .collect();
            if missing.is_empty() {
                log("Everything is already applied.".into());
                out.send(Event::MaintFinished(slot));
                return;
            }
            let (mut ok, mut explorer, mut restart) = (0, false, false);
            for t in &missing {
                let mut sink = |s: String| log(s);
                match tweaks::set(t, true, false, &mut sink) {
                    Ok(()) => {
                        ok += 1;
                        explorer |= t.restart_explorer;
                        restart |= t.requires_restart;
                    }
                    Err(e) => log(format!("  failed: {}: {e}", t.name)),
                }
            }
            if explorer {
                log("Restarting Explorer...".into());
                tweaks::restart_explorer();
            }
            log(format!(
                "Reapplied {ok} of {}.{}",
                missing.len(),
                if restart {
                    " Restart your PC to finish."
                } else {
                    ""
                }
            ));
            out.send(Event::MaintFinished(slot));
        });
    }

    pub fn restore_point(&self, slot: usize) {
        self.spawn(move |out| {
            out.send(Event::Log(
                Log::Maintenance,
                "Creating restore point...".into(),
            ));
            let msg = match system::create_restore_point() {
                Ok(()) => "Restore point created.".to_string(),
                Err(e) => format!("Failed: {e}"),
            };
            out.send(Event::Log(Log::Maintenance, msg));
            out.send(Event::MaintFinished(slot));
        });
    }

    pub fn restart_explorer(&self, slot: usize) {
        self.spawn(move |out| {
            out.send(Event::Log(
                Log::Maintenance,
                "Restarting Explorer...".into(),
            ));
            tweaks::restart_explorer();
            out.send(Event::Log(Log::Maintenance, "Explorer restarted.".into()));
            out.send(Event::MaintFinished(slot));
        });
    }
}

fn settle(t: &Tweak, want: bool, error: &Option<String>) -> bool {
    if !t.detect.is_empty() {
        tweaks::detect(t)
    } else if error.is_none() {
        want
    } else {
        !want
    }
}
