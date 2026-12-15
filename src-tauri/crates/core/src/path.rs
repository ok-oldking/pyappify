use std::env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const BASE_DIR: &str = "data";
const APPS_DIR: &str = "apps";
pub const PYTHON_ROOT_DIR: &str = "python";
const WORKING_DIR_NAME: &str = "working";

enum Layout {
    Installed(PathBuf),
    Staging(PathBuf),
}

static LAYOUT: OnceLock<Layout> = OnceLock::new();

/// The builder prepares one app at a time. Keep its staging path short because
/// pip can hit MAX_PATH on Windows before the final package is even moved.
pub fn set_staging_root(root: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(root.is_absolute(), "Expected an absolute staging path");
    LAYOUT
        .set(Layout::Staging(root.to_path_buf()))
        .map_err(|_| anyhow::anyhow!("Installation root already set"))
}

fn layout() -> &'static Layout {
    LAYOUT.get_or_init(|| {
        Layout::Installed(env::current_dir().expect("Failed to get current directory"))
    })
}

fn install_root() -> &'static Path {
    match layout() {
        Layout::Installed(root) | Layout::Staging(root) => root,
    }
}

pub fn get_log_dir() -> PathBuf {
    PathBuf::from(BASE_DIR).join("logs")
}
fn get_base_dir() -> PathBuf {
    install_root().join(BASE_DIR)
}
pub fn get_python_dir(app_name: &str) -> PathBuf {
    get_app_base_path(app_name).join(PYTHON_ROOT_DIR)
}

pub fn get_cwd() -> PathBuf {
    install_root().to_path_buf()
}

pub fn get_python_exe(app_name: &str, use_pythonw: bool) -> PathBuf {
    get_python_dir(app_name).join(crate::platform::interpreter(use_pythonw))
}

pub fn get_app_repo_path(app_name: &str) -> PathBuf {
    get_app_base_path(app_name).join("repo")
}

pub fn get_app_base_path(app_name: &str) -> PathBuf {
    match layout() {
        Layout::Installed(root) => root.join(BASE_DIR).join(APPS_DIR).join(app_name),
        Layout::Staging(root) => root.join("app"),
    }
}

pub fn get_app_working_dir_path(app_name: &str) -> PathBuf {
    get_app_base_path(app_name).join(WORKING_DIR_NAME)
}

/// The working directory that belongs to an app's bare repository: the
/// `working` folder next to `repo`.
pub fn get_working_dir_for_repo(repo_path: &Path) -> PathBuf {
    repo_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(WORKING_DIR_NAME)
}

/// `to` relative to the directory `from_dir`. Both must be absolute.
pub fn relative_path(from_dir: &Path, to: &Path) -> PathBuf {
    let from: Vec<_> = from_dir.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut result = PathBuf::new();
    for _ in common..from.len() {
        result.push("..");
    }
    for component in &to[common..] {
        result.push(component);
    }
    result
}
pub fn get_pip_cache_dir() -> PathBuf {
    install_root().join("cache").join("pip")
}

pub fn get_config_dir() -> PathBuf {
    get_base_dir().join("config")
}

fn strip_extended_path_prefix(path_str: &str) -> String {
    if let Some(stripped) = path_str.strip_prefix("\\\\?\\") {
        stripped.to_string()
    } else {
        path_str.to_string()
    }
}

pub fn path_to_abs(path: &Path) -> String {
    if let Ok(absolute_path_buf) = path.canonicalize() {
        if let Some(s_ref) = absolute_path_buf.to_str() {
            return strip_extended_path_prefix(s_ref);
        }
    } else {
        if let Ok(current_dir) = env::current_dir() {
            let absolute_path_buf = current_dir.join(path);
            if let Some(s_ref) = absolute_path_buf.to_str() {
                return strip_extended_path_prefix(s_ref);
            }
        }
    }

    let path_cow = path.to_string_lossy();
    strip_extended_path_prefix(&path_cow)
}

pub fn find_script_or_executable(
    script: &str,
    working_dir: &Path,
    script_dir: &Path,
) -> anyhow::Result<PathBuf> {
    let script_in_cwd = working_dir.join(script);
    if script_in_cwd.is_file() {
        return Ok(script_in_cwd);
    }

    let script_in_venv_scripts = script_dir.join(script);
    if script_in_venv_scripts.is_file() {
        return Ok(script_in_venv_scripts);
    }

    let extensions = if cfg!(windows) {
        vec![".exe", ".bat", ".cmd", ".ps1", ""]
    } else {
        vec!["", ".sh"]
    };

    if let Some(exec_path) = extensions
        .iter()
        .map(|ext| script_dir.join(format!("{}{}", script, ext)))
        .find(|path| path.is_file())
    {
        return Ok(exec_path);
    }

    let err_msg = format!(
        "Script '{}' not found in '{}' or as an executable in '{}'",
        script,
        working_dir.display(),
        script_dir.display()
    );
    Err(anyhow::anyhow!(err_msg))
}
