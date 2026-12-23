#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod background;
#[cfg(windows)]
mod basic_screen;
mod bundled;
mod bundled_playbook;
#[cfg(test)]
mod catalog_check;
mod data;
mod engine;
mod gpu;
mod rpc;
mod scrollfx;
mod settings;
mod snow;
mod playbook_run;
mod setup_screen;
mod theme;
mod toolkit;
mod ui;
mod vitals;
mod win;

fn main() -> eframe::Result<()> {
    bundled::extract();
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = playbook_run::cli(&args) {
        std::process::exit(code);
    }
    engine::system::cleanup_update();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Splure OS Apex")
        .with_inner_size([1100.0, 740.0])
        .with_min_inner_size([880.0, 560.0])
        .with_decorations(false);
    if let Some(w) = settings::Settings::load().window {
        if w.w >= 400.0 && w.h >= 300.0 && w.x > -10000.0 && w.y > -10000.0 {
            viewport = viewport
                .with_position([w.x, w.y])
                .with_inner_size([w.w, w.h])
                .with_maximized(w.maximized);
        }
    }
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    eframe::run_native(
        "Splure OS Apex",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(ui::ApexApp::new(&cc.egui_ctx, cc.gl.as_ref())))
        }),
    )
}

/// The window and taskbar icon.
fn app_icon() -> Option<eframe::egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/splure.png")).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(eframe::egui::IconData { rgba: img.into_raw(), width, height })
}
