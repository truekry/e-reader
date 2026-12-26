#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use e_reader::app::ReaderApp;
use e_reader::model::APP_NAME;
use eframe::egui;

/// App icon for the title bar and taskbar. The same artwork is embedded as a
/// Win32 resource by `build.rs` for Explorer.
fn load_icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon/e-reader.png");
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .expect("embedded application icon is a valid PNG")
        .to_rgba8();
    egui::IconData {
        rgba: image.as_raw().clone(),
        width: image.width(),
        height: image.height(),
    }
}

#[cfg(windows)]
fn prefer_efficiency() {
    use windows_sys::Win32::System::Threading::*;
    let policy = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    };
    // EcoQoS is advisory. Older Windows versions can ignore the request.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            std::ptr::from_ref(&policy).cast(),
            std::mem::size_of_val(&policy) as u32,
        );
    }
}

fn main() -> eframe::Result {
    #[cfg(windows)]
    prefer_efficiency();
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([360.0, 420.0])
            .with_title(APP_NAME)
            .with_icon(Arc::new(load_icon())),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(ReaderApp::new(cc, initial_path)))),
    )
}
