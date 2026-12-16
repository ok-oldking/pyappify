//! Portable archives start the bundled interpreter without starting Tauri.
use anyhow::{ensure, Context, Result};
use pyappify_core::{app::App, path::find_script_or_executable, process::RemovePythonEnvsExt};
use std::{env, fs, path::Path, process::Command};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

pub fn try_launch() -> bool {
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let (Some(root), Some(name)) = (exe.parent(), exe.file_stem()) else {
        return false;
    };
    let app_dir = root.join("data/apps").join(name);
    let package = app_dir.join("pyappify-package.json").is_file();
    if !package && !app_dir.join("pyappify-portable.json").is_file() {
        return false;
    }
    if let Err(error) = launch(&exe, &app_dir, package) {
        let message = format!("Could not start the portable app.\n\n{error:#}\n\nExtract the complete archive and try again.\0");
        let wide = message.encode_utf16().collect::<Vec<_>>();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                wide.as_ptr(),
                std::ptr::null(),
                MB_OK | MB_ICONERROR,
            );
        }
        std::process::exit(1);
    }
    true
}

fn launch(exe: &Path, dir: &Path, package: bool) -> Result<()> {
    let state = dir.join("app.json");
    let saved: App = serde_json::from_slice(&fs::read(&state).context("Missing app.json")?)?;
    let working = dir.join("working");
    let yaml = working.join("pyappify.yml");
    let config = if yaml.is_file() {
        App::from_yaml(&fs::read_to_string(yaml)?)?
    } else {
        saved.clone()
    };
    let profile = config.require_profile(&saved.current_profile)?;
    let python = dir.join("python");
    let entry = find_script_or_executable(&profile.main_script, &working, &python.join("Scripts"))?;
    let entry = entry.canonicalize()?;
    ensure!(
        entry.starts_with(working.canonicalize()?) || entry.starts_with(python.canonicalize()?),
        "Entry point outside the portable app"
    );
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--repair") {
        return repair(exe, dir, &working, &python, package);
    }
    // A plain second launch focuses the running app. Launches with arguments (headless
    // tasks, other profiles of the same app) always start a new process.
    if args.is_empty() && focus_running(&python) {
        return Ok(());
    }
    if profile.is_admin() && unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() } == 0 {
        let status = crate::runas::Command::new(exe).args(&args).status()?;
        ensure!(
            status.success(),
            "Administrator access was cancelled or unavailable"
        );
        return Ok(());
    }
    let mut command = if entry
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("py"))
    {
        let mut cmd = Command::new(python.join(if profile.use_pythonw() {
            "pythonw.exe"
        } else {
            "python.exe"
        }));
        cmd.arg(entry);
        cmd
    } else {
        Command::new(entry)
    };
    command.clear_python_envs();
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("PYAPPIFY_")
        {
            command.env_remove(key);
        }
    }
    if !profile.python_path.is_empty() {
        command.env("PYTHONPATH", &profile.python_path);
    }
    if package {
        command.env("PYAPPIFY_PACKAGE_DIR", dir);
    } else if !dir.join("repo").exists() {
        if let Some(version) = &saved.current_version {
            command
                .env("PYAPPIFY_APP_VERSION", version)
                .env("PYAPPIFY_APP_STARTING_VERSION", version);
        }
    }
    command
        .current_dir(&working)
        .args(args)
        .env("PYAPPIFY_APP_JSON_PATH", state)
        .env("PYAPPIFY_APP_PROFILE", &saved.current_profile)
        .env("PYAPPIFY_UPGRADEABLE", "0")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUNBUFFERED", "1")
        .spawn()
        .with_context(|| format!("Starting {}", profile.main_script))?;
    Ok(())
}

/// Verify and restore the package's files from its full ZIP with the bundled Python client.
fn repair(exe: &Path, dir: &Path, working: &Path, python: &Path, package: bool) -> Result<()> {
    ensure!(
        package,
        "This archive has no update package information to repair from. Download and extract the full archive again."
    );
    let mut command = Command::new(python.join("python.exe"));
    command.clear_python_envs();
    if working.join("pyappify").is_dir() {
        command.env("PYTHONPATH", working); // ok-script apps can inline the client
    }
    let run_cmd = exe.with_extension("cmd");
    command
        .current_dir(dir) // the repair can replace files under working
        .args([
            "-c",
            "from pyappify.package_update import main; raise SystemExit(main())",
            "--repair",
        ]);
    if run_cmd.is_file() {
        command.arg("--run-cmd").arg(run_cmd);
    }
    let status = command
        .env("PYAPPIFY_PACKAGE_DIR", dir)
        .env("PYTHONIOENCODING", "utf-8")
        .status()
        .context("Starting the repair")?;
    ensure!(status.success(), "The repair failed ({status})");
    Ok(())
}

/// Bring the main window of a process running this app's interpreter to the front.
fn focus_running(python: &Path) -> bool {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow, ShowWindow, GW_OWNER, SW_RESTORE,
    };

    let Ok(python) = python.canonicalize() else {
        return false;
    };
    let image = |pid: u32| -> Option<std::path::PathBuf> {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut buffer = vec![0u16; 32768];
            let mut size = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size);
            CloseHandle(process);
            (ok != 0).then(|| std::ffi::OsString::from_wide(&buffer[..size as usize]).into())
        }
    };
    let mut pids = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot as isize == -1 {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let pid = entry.th32ProcessID;
            if pid != std::process::id()
                && image(pid)
                    .and_then(|path| path.canonicalize().ok())
                    .is_some_and(|path| path.parent() == Some(python.as_path()))
            {
                pids.push(pid);
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    if pids.is_empty() {
        return false;
    }
    struct Search {
        pids: Vec<u32>,
        found: HWND,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
        let search = &mut *(data as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if search.pids.contains(&pid)
            && IsWindowVisible(hwnd) != 0
            && GetWindow(hwnd, GW_OWNER).is_null()
        {
            search.found = hwnd;
            return 0;
        }
        1
    }
    let mut search = Search {
        pids,
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(visit), &mut search as *mut Search as LPARAM);
        if search.found.is_null() {
            // A headless task or a starting app has no window yet: start the app normally.
            return false;
        }
        if IsIconic(search.found) != 0 {
            ShowWindow(search.found, SW_RESTORE);
        }
        SetForegroundWindow(search.found);
    }
    true
}
