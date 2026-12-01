//! EV3 Studio desktop app (Tauri 2).
//!
//! The whole editor, compiler and simulator run in the web view (WebAssembly core, same build
//! as the browser version). This crate only adds what a browser cannot do:
//! - native open/save dialogs and file writes ([`commands::open_file`], [`commands::save_text`],
//!   [`commands::save_binary`]);
//! - saving a compiled program into a microSD-card folder ([`commands::save_sd_folder`]);
//! - picking the real brick font BMPs ([`commands::pick_font_files`]);
//! - the native macOS menu bar ([`menu`]);
//! - the brick connection over USB, WiFi and Bluetooth serial ([`brick`]), with a simulated
//!   brick when `EV3_STUDIO_MOCK_BRICK=1`.

pub mod brick;
pub mod commands;
pub mod error;
pub mod files;
pub mod menu;

/// Start the app (called by `main`).
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(brick::BrickState::new())
        .on_menu_event(menu::on_menu_event)
        .invoke_handler(tauri::generate_handler![
            commands::open_file,
            commands::save_text,
            commands::save_binary,
            commands::save_sd_folder,
            commands::pick_font_files,
            commands::brick_scan,
            commands::brick_connect,
            commands::brick_disconnect,
            commands::brick_status,
            commands::brick_download_and_run,
            commands::brick_stop,
            menu::set_menu,
        ])
        .run(tauri::generate_context!())
        .expect("error while running EV3 Studio");
}
