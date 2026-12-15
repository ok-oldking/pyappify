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
