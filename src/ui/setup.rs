use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::{ApexApp, Page, VERSION};

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SetupFile {
    app: String,
    version: String,
    tweaks: BTreeMap<String, bool>,
    apps: Vec<String>,
}

impl ApexApp {
    pub(super) fn export_setup(&mut self) {
        if self.maint.busy[4] {
            return;
        }
        let file = SetupFile {
            app: "Splure OS Apex".into(),
            version: VERSION.into(),
            tweaks: self
                .catalog
                .tweaks
                .iter()
                .enumerate()
                .map(|(i, t)| (t.id.clone(), self.tweaks[i].on))
                .collect(),
            apps: self
                .catalog
                .apps
                .iter()
                .enumerate()
                .filter(|(i, _)| self.apps[*i].installed || self.apps[*i].selected)
                .map(|(_, a)| a.id.clone())
                .collect(),
        };
        match serde_json::to_string_pretty(&file) {
            Ok(json) => {
                self.maint.busy[4] = true;
                self.engine.save_setup(json);
            }
            Err(e) => self.maint_log(format!("Couldn't build the setup file: {e}")),
        }
    }

    pub(super) fn import_setup(&mut self) {
        if self.maint.busy[4] {
            return;
        }
        self.maint.busy[4] = true;
        self.engine.load_setup();
    }

    pub(super) fn setup_saved(&mut self, r: Result<Option<String>, String>) {
        self.maint.busy[4] = false;
        match r {
            Ok(Some(path)) => {
                self.maint_log(format!("Setup saved to {path}"));
                self.log_activity("Exported", "setup file");
            }
            Ok(None) => {}
            Err(e) => self.maint_log(format!("Couldn't save the setup file: {e}")),
        }
    }

    pub(super) fn setup_loaded(&mut self, r: Result<Option<String>, String>, now: f64) {
        self.maint.busy[4] = false;
        let text = match r {
            Ok(Some(t)) => t,
            Ok(None) => return,
            Err(e) => {
                self.maint_log(format!("Couldn't open the setup file: {e}"));
                return;
            }
        };
        let file: SetupFile = match serde_json::from_str(&text) {
            Ok(f) => f,
            Err(_) => {
                self.maint_log("That file isn't a Splure OS Apex setup.".into());
                return;
            }
        };
        if self.batch_busy {
            self.maint_log("Wait for the current changes to finish, then import again.".into());
            return;
        }

        let mut queued = 0;
        let mut first = None;
        for (i, t) in self.catalog.tweaks.iter().enumerate() {
            let Some(&want) = file.tweaks.get(&t.id) else {
                continue;
            };
            let st = &self.tweaks[i];
            if st.busy || st.on == want || (!want && !t.can_revert) {
                self.queue.remove(&i);
                continue;
            }
            self.queue.insert(i, want);
            queued += 1;
            if first.is_none() {
                first = self.tweak_slot(i);
            }
        }

        let mut picked = 0;
        if !self.apps_pane.busy {
            for (i, a) in self.catalog.apps.iter().enumerate() {
                let want = file.apps.iter().any(|id| id.eq_ignore_ascii_case(&a.id));
                let s = &mut self.apps[i];
                s.selected = want && !s.installed;
                picked += s.selected as usize;
            }
            if picked > 0 && !self.apps_pane.loaded {
                self.refresh_apps();
            }
        }

        let msg = format!(
            "Loaded setup: {} to apply, {} to install.",
            plural(queued, "tweak change"),
            plural(picked, "app")
        );
        self.maint_log(msg.clone());
        self.log_activity("Imported", "setup file");
        if queued == 0 && picked == 0 {
            return;
        }
        let page = match first {
            Some(s) => [Page::Tweaks, Page::Debloat, Page::Customize][s],
            None => Page::Apps,
        };
        self.go(page, now);
        if let Some(s) = first {
            self.tweak_status[s] = format!("{msg} Review the queue, then apply.");
        } else {
            self.apps_pane.status = format!("{msg} Press Install when ready.");
        }
        self.invalidate();
    }

    pub(super) fn maint_log(&mut self, s: String) {
        self.maint
            .log
            .push(format!("[{}] {s}", crate::win::local_hms()));
        self.invalidate();
    }
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}
