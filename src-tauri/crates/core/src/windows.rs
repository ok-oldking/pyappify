use std::path::Path;

pub(crate) fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let moved = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };

    if moved == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn system_default_path() -> String {
    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    [
        format!("{}\\system32", system_root),
        system_root.clone(),
        format!("{}\\System32\\Wbem", system_root),
        format!("{}\\System32\\WindowsPowerShell\\v1.0\\", system_root),
        format!("{}\\System32\\OpenSSH\\", system_root),
    ]
    .join(";")
}

pub(crate) fn configure_env(cmd: &mut std::process::Command) {
    cmd.env_remove("Path")
        .env_remove("PATH")
        .env("PATH", system_default_path());
}

pub(crate) fn hide_console(cmd: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub(crate) fn interpreter(gui: bool) -> &'static str {
    if gui {
        "pythonw.exe"
    } else {
        "python.exe"
    }
}
