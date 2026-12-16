use crate::{
    command::{self, new_cmd},
    emit_error, emit_info,
    path::{get_python_dir, get_python_exe},
    pip_mirror,
    process::RemovePythonEnvsExt,
};
use anyhow::{anyhow, Context, Error};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::{fs, io};
use tokio::io::AsyncWriteExt;
use walkdir::WalkDir;

pub const PIP_UPDATE_NEEDED_MARKER: &str = ".pip_update_needed.tmp";

#[derive(Default)]
pub struct PipOptions {
    pub cache_dir: Option<PathBuf>,
    pub index_url: Option<String>,
}

/// Compare the installed profile's manifests only after the replacement wheels
/// are present. Send the manifests over stdin, including long lock files.
pub async fn cleanup_removed_requirements(
    app_name: &str,
    previous: &str,
    current: &str,
) -> Result<(), Error> {
    let mut cmd = new_cmd(get_python_exe(app_name, false));
    cmd.clear_python_envs();
    let mut child = cmd
        .args(["-I", "-B", "-c", include_str!("pip_cleanup.py")])
        .arg(get_python_dir(app_name))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Failed to start dependency cleanup")?;
    crate::platform::stop_with_launcher(&child);
    let mut stdin = child.stdin.take().context("Missing cleanup input pipe")?;
    let input = serde_json::to_vec(&(previous, current))?;
    let write = async move { stdin.write_all(&input).await };
    let (written, output) = tokio::join!(write, child.wait_with_output());
    let output = output?;
    anyhow::ensure!(
        output.status.success(),
        "Dependency cleanup failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    written?;
    let message = String::from_utf8_lossy(&output.stdout);
    if !message.trim().is_empty() {
        emit_info!(app_name, "{}", message.trim());
    }
    Ok(())
}

pub async fn install_requirements(
    app_name: &str,
    requirements: &str,
    project_dir: &Path,
    pip_args: &str,
    options: PipOptions,
) -> Result<(), Error> {
    let python_exe = get_python_exe(app_name, false);
    if !python_exe.exists() {
        return Err(anyhow!(
            "Python executable not found at {}",
            python_exe.display()
        ));
    }
    if !project_dir.is_dir() {
        return Err(anyhow!(
            "Project directory for pip execution not found or not a directory: {}",
            project_dir.display()
        ));
    }
    let PipOptions {
        cache_dir: pip_cache_dir,
        index_url: pip_index_url,
    } = options;
    let pip_install_desc = if requirements.ends_with(".txt") {
        let requirements_path = project_dir.join(requirements);
        format!(
            "{} -m pip install -r {}",
            python_exe.display(),
            requirements_path.display()
        )
    } else {
        format!("{} -m pip install {}", python_exe.display(), requirements)
    };
    let requirements_path = if requirements.ends_with(".txt") {
        let requirements_path = project_dir.join(requirements);
        if !requirements_path.exists() {
            return Err(anyhow!(
                "Requirements file not found at {}",
                requirements_path.display()
            ));
        }
        Some(requirements_path)
    } else {
        None
    };
    let explicit_index = pip_args.split_whitespace().any(|arg| {
        arg == "--index-url"
            || arg == "-i"
            || arg.starts_with("--index-url=")
            || (arg.starts_with("-i") && !arg.starts_with("--"))
    });
    let mut index_url = if explicit_index { None } else { pip_index_url };
    let mut automatic = false;
    if !explicit_index
        && index_url.is_none()
        && !pip_mirror::pip_has_index_config(&python_exe).await
    {
        index_url = pip_mirror::auto_url(app_name).await;
        automatic = index_url.is_some();
    }
    let build_pip_install_cmd = |index_url: Option<&str>| {
        let mut pip_install_cmd = new_cmd(&python_exe);
        pip_install_cmd
            .current_dir(project_dir)
            .arg("-m")
            .arg("pip")
            .arg("install")
            .arg("--no-warn-script-location");
        pip_install_cmd.clear_python_envs();
        pip_install_cmd.args(pip_args.split_whitespace());
        match &requirements_path {
            Some(requirements_path) => pip_install_cmd.arg("-r").arg(requirements_path),
            None => pip_install_cmd.arg(requirements),
        };
        if let Some(cache_dir) = &pip_cache_dir {
            pip_install_cmd.arg("--cache-dir").arg(cache_dir);
        }
        if let Some(index_url) = index_url {
            pip_install_cmd.arg("--index-url").arg(index_url);
        }
        pip_install_cmd
    };

    let marker_path = project_dir.join(PIP_UPDATE_NEEDED_MARKER);
    fs::File::create(&marker_path)?;

    let mut result = run_pip_install(
        build_pip_install_cmd(index_url.as_deref()),
        app_name,
        &pip_install_desc,
        index_url.as_deref(),
    )
    .await;
    if result.is_err() && automatic {
        emit_info!(
            app_name,
            "pip install with {} failed; retrying with pip's default index",
            index_url.as_deref().unwrap_or_default()
        );
        pip_mirror::forget_auto_url();
        result = run_pip_install(
            build_pip_install_cmd(None),
            app_name,
            &pip_install_desc,
            None,
        )
        .await;
    }
    result?;

    if marker_path.exists() {
        let _ = fs::remove_file(&marker_path);
    }

    clean_python_install(app_name, get_python_dir(app_name).as_ref())?;
    emit_info!(
        app_name,
        "Successfully installed requirements from '{}'.",
        requirements
    );
    Ok(())
}

/// Run pip; a failure caused by an unreachable index becomes a translated
/// hint to check the network or switch the pip mirror.
async fn run_pip_install(
    pip_install_cmd: tokio::process::Command,
    app_name: &str,
    pip_install_desc: &str,
    index_url: Option<&str>,
) -> Result<(), Error> {
    let output = Arc::new(Mutex::new(String::new()));
    match command::run_command_and_capture_output(
        pip_install_cmd,
        app_name,
        pip_install_desc,
        output.clone(),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(error) => {
            let pip_output = output.lock().unwrap().clone();
            if !pip_mirror::is_network_error(&pip_output) {
                return Err(error);
            }
            let index = index_url.unwrap_or("pip default");
            let message = rust_i18n::t!("message.pip_network_error", index = index).to_string();
            emit_error!(app_name, "{}", message);
            Err(anyhow!(message))
        }
    }
}

pub fn clean_python_install(app_name: &str, path: &Path) -> io::Result<()> {
    let folders_to_delete = ["Doc", "libs", "include", "share"];
    for folder_name in folders_to_delete {
        let folder_path = path.join(folder_name);
        if folder_path.is_dir() {
            fs::remove_dir_all(&folder_path)?;
            emit_info!(app_name, "Cleaned up folder {}", folder_path.display());
        }
    }

    let site_packages_path = path.join("Lib").join("site-packages");
    if site_packages_path.is_dir() {
        for entry in WalkDir::new(&site_packages_path)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let file_path = entry.path();

            if entry.file_type().is_dir() && entry.file_name().to_string_lossy().starts_with('~') {
                fs::remove_dir_all(file_path)?;
                emit_info!(
                    app_name,
                    "Cleaned up temp directory {}",
                    file_path.display()
                );
            }
        }
    }

    Ok(())
}
