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
            let entry = &ICO[img_off..img_off + sz];
            if entry.starts_with(b"\x89PNG\r\n\x1a\n") {
                if let Ok(icon) = eframe::icon_data::from_png_bytes(entry) {
                    return Some(icon);
                }
            } else if entry.len() >= 40 {
                // 32-bpp DIB (BITMAPINFOHEADER + bottom-up BGRA pixels)
                let hdr_size = u32::from_le_bytes(entry[0..4].try_into().ok()?) as usize;
                let bw = i32::from_le_bytes(entry[4..8].try_into().ok()?).unsigned_abs() as usize;
                let bpp = u16::from_le_bytes(entry[14..16].try_into().ok()?);
                let bh = bw; // ICO height field is 2*h (XOR + AND masks)
                let pixel_bytes = bw.checked_mul(bh)?.checked_mul(4)?;
                if bpp == 32 && hdr_size >= 40 && hdr_size + pixel_bytes <= entry.len() {
                    let src = &entry[hdr_size..hdr_size + pixel_bytes];
                    let mut rgba = vec![0u8; pixel_bytes];
                    for y in 0..bh {
                        let src_row = &src[(bh - 1 - y) * bw * 4..(bh - y) * bw * 4];
                        let dst_row = &mut rgba[y * bw * 4..(y + 1) * bw * 4];
                        for x in 0..bw {
                            dst_row[x * 4] = src_row[x * 4 + 2];
                            dst_row[x * 4 + 1] = src_row[x * 4 + 1];
                            dst_row[x * 4 + 2] = src_row[x * 4];
                            dst_row[x * 4 + 3] = src_row[x * 4 + 3];
                        }
                    }
                    return Some(egui::IconData {
                        rgba,
                        width: bw as u32,
                        height: bh as u32,
                    });
                }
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
        .with_inner_size([800.0, 560.0])
        .with_min_inner_size([800.0, 560.0])
        .with_drag_and_drop(true);
    if let Some(icon) = load_app_icon_256() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "RuNii",
        options,
        Box::new(move |_cc| Ok(Box::new(NiiViewerApp::new(initial_files)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_256_icon() {
        let icon = load_app_icon_256().expect("256x256 icon should decode from .ico");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
