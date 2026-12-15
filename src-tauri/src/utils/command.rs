pub use pyappify_core::command::*;
#[cfg(not(windows))]
use tokio::process::Command;
#[cfg(windows)]
use windows_sys::Win32::UI::Shell::IsUserAnAdmin;
#[cfg(windows)]
pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin().is_positive() }
}

#[cfg(not(windows))]
pub async fn is_admin() -> bool {
    if let Ok(output) = Command::new("id").arg("-u").output().await {
        if output.status.success() {
            return String::from_utf8_lossy(&output.stdout).trim() == "0";
        }
    }
    false
}
