#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui;
use txtpromto::app::App;

fn main() -> eframe::Result {
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/icon-256.png"))
        .expect("the built-in icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("txtPromto")
            .with_app_id("txtpromto")
            .with_icon(icon)
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([640.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("txtpromto", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx, file)))))
}
