pub use pyappify_core::path::*;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};
pub fn get_start_dir(app_handle: AppHandle) -> PathBuf {
    app_handle
        .path()
        .config_dir()
        .map(|path| path.join("Microsoft\\Windows\\Start Menu\\Programs"))
        .unwrap()
}
