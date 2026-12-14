#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod colormaps;
mod nifti_io;
mod watcher;
mod yoke;

use app::NiiViewerApp;
use std::path::PathBuf;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

fn load_app_icon_256() -> Option<egui::IconData> {
    const ICO: &[u8] = include_bytes!("nifti_viewer_icon.ico");
    if ICO.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ICO[4], ICO[5]]) as usize;
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > ICO.len() {
            break;
        }
        // In ICO format, width/height == 0 means 256.
        let w = ICO[off];
        let h = ICO[off + 1];
        let sz = u32::from_le_bytes(ICO[off + 8..off + 12].try_into().ok()?) as usize;
        let img_off = u32::from_le_bytes(ICO[off + 12..off + 16].try_into().ok()?) as usize;
        if w == 0 && h == 0 && img_off + sz <= ICO.len() {
            if let Ok(icon) = eframe::icon_data::from_png_bytes(&ICO[img_off..img_off + sz]) {
                return Some(icon);
            }
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("RuNii {}", APP_VERSION);
        return Ok(());
    }
    let initial_files: Vec<PathBuf> = args.into_iter().map(PathBuf::from).collect();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("RuNii v{}", APP_VERSION))
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([800.0, 560.0])
        .with_drag_and_drop(true);
    if let Some(icon) = load_app_icon_256() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "RuNii",
        options,
        Box::new(move |_cc| Ok(Box::new(NiiViewerApp::new(initial_files)))),
    )
}
