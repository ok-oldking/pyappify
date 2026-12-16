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

/// Kill the process when the launcher or builder exits, also when it is closed mid-install.
/// pip only prepares the app: one that outlives a closed launcher keeps an old index and makes
/// the next launcher report the app as running. Never use this for the app itself.
pub(crate) fn stop_with_launcher(child: &tokio::process::Child) {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    // The handle stays open for the life of the process. Windows closes it on exit,
    // which terminates every process still in the job.
    static JOB: OnceLock<usize> = OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return 0;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        job as usize
    });
    if let (true, Some(handle)) = (job != 0, child.raw_handle()) {
        if unsafe { AssignProcessToJobObject(job as _, handle as _) } == 0 {
            tracing::warn!(
                "Could not tie the process to the launcher: {}",
                std::io::Error::last_os_error()
            );
        }
    }
}

pub(crate) fn interpreter(gui: bool) -> &'static str {
    if gui {
        "pythonw.exe"
    } else {
        "python.exe"
    }
}
