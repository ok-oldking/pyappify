//! Package one profile per invocation. All mutable app paths are inside a fresh staging root.
use anyhow::{bail, ensure, Context, Result};
use pyappify_core::{
    app::{save_app_config_to_json, App, AppUpdateState, YML_FILE_NAME},
    compatibility::{check_launcher, python_series},
    git, path, pip, pip_mirror,
    process::RemovePythonEnvsExt,
    progress,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const USAGE: &str = "pyappify-builder -c setup -p <profile> [--setup-version <tag>]
    [--app-root <directory>] [--output-dir <directory>] [--python-archive <file>]
Reads pyappify.yml from the app root. Both directories default to the current directory.
The output must have no existing data/apps/<name>. An optional cached Python archive
must match the profile and have the same layout as the downloaded distribution.";

#[derive(Debug)]
struct Options {
    root: PathBuf,
    output: PathBuf,
    profile: String,
    version: Option<String>,
    archive: Option<PathBuf>,
}

impl Options {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut args = args.into_iter();
        let mut root = PathBuf::from(".");
        let mut output = PathBuf::from(".");
        let mut profile = None;
        let mut version = None;
        let mut archive = None;
        let mut setup = false;
        while let Some(flag) = args.next() {
            let value = args
                .next()
                .filter(|arg| !arg.is_empty() && !arg.starts_with('-'))
                .with_context(|| format!("Missing value for {flag}"))?;
            match flag.as_str() {
                "-c" | "--command" => {
                    ensure!(value == "setup", "Expected -c setup");
                    setup = true;
                }
                "-p" | "--profile" => profile = Some(value),
                "--app-root" => root = value.into(),
                "--output-dir" => output = value.into(),
                "--python-archive" => {
                    archive = Some(
                        fs::canonicalize(&value)
                            .with_context(|| format!("Missing Python archive {value}"))?,
                    )
                }
                "--setup-version" => {
                    ensure!(git::is_version_tag(&value), "Invalid setup version {value}");
                    version = Some(value);
                }
                _ => bail!("Unknown builder option {flag}"),
            }
        }
        ensure!(setup, "{USAGE}");
        Ok(Self {
            root,
            output,
            profile: profile.context("Missing -p <profile>")?,
            version,
            archive,
        })
    }
}

fn read_app(root: &Path) -> Result<App> {
    let file = root.join(YML_FILE_NAME);
    fs::read_to_string(&file)
        .map_err(anyhow::Error::from)
        .and_then(|s| App::from_yaml(&s))
        .with_context(|| format!("Cannot read {}", file.display()))
}

async fn prepare(mut app: App, options: &Options, cache: PathBuf) -> Result<()> {
    let name = app.name.clone();
    let repo = app.get_repo_path();
    git::ensure_repository(&app).await?;
    if let Some(tag) = options.version.as_deref() {
        git::checkout_version_tag(&name, &repo, tag)
            .await
            .with_context(|| format!("Cannot prepare requested tag '{tag}'"))?;
    }
    let working = path::get_app_working_dir_path(&name);
    if working.join(YML_FILE_NAME).try_exists()? {
        let target = read_app(&working)?;
        ensure!(
            target.name == name,
            "Expected app {name}, found {}",
            target.name
        );
        app = target;
    }
    check_launcher(
        env!("CARGO_PKG_VERSION"),
        app.minimum_launcher_version.as_deref(),
    )?;
    let (versions, head) = git::local_versions(&name, &repo)?;
    // A prerelease and a stable tag can point to the same commit.
    let version = options
        .version
        .as_ref()
        .or_else(|| versions.iter().find(|v| git::is_release_version(v)))
        .cloned()
        .unwrap_or(head);
    let profile = app.require_profile(&options.profile)?;
    python_series(&profile.requires_python)?;
    ensure!(
        !profile.main_script.is_empty(),
        "Profile {} has no main_script",
        profile.name
    );
    let python = match &options.archive {
        Some(file) => {
            pyappify_builder::install_python_archive(&name, file, &profile.requires_python)?
        }
        None => pyappify_builder::setup_python_env(name.clone(), &profile.requires_python).await?,
    };
    if !profile.requirements.is_empty() {
        pip::install_requirements(
            &name,
            &profile.requirements,
            &working,
            &profile.pip_args,
            pip::PipOptions {
                cache_dir: Some(cache),
                index_url: None,
            },
        )
        .await?;
    }
    path::find_script_or_executable(
        &profile.main_script,
        &working,
        &path::get_python_dir(&name).join("Scripts"),
    )?;
    let status = Command::new(python)
        .clear_python_envs()
        .args([
            "-I",
            "-c",
            "import sys, pip; assert sys.version_info >= (3, 10)",
        ])
        .status()
        .context("Failed to run packaged Python")?;
    ensure!(status.success(), "Packaged Python or pip failed validation");
    if profile.use_pythonw() {
        ensure!(
            path::get_python_exe(&name, true).is_file(),
            "Missing pythonw.exe"
        );
    }
    app.current_profile.clone_from(&options.profile);
    app.current_version = Some(version);
    app.available_versions = versions;
    app.installed = true;
    app.running = false;
    app.update_state = AppUpdateState::Idle;
    app.update_target_version = None;
    app.update_error = None;
    app.app_starting_version = None;
    app.update_note.clear();
    save_app_config_to_json(&app).await
}

fn main() -> Result<()> {
    if matches!(env::args().nth(1).as_deref(), Some("-h" | "--help")) {
        println!("{USAGE}");
        return Ok(());
    }
    let options = Options::parse(env::args().skip(1))?;
    let mut app = read_app(&options.root)?;
    let profile = app.require_profile(&options.profile)?;
    ensure!(
        !profile.git_url.is_empty(),
        "Provide a git_url or a local snapshot repository"
    );
    let source = options.root.join(&profile.git_url);
    if source.is_dir() {
        let absolute = path::path_to_abs(&source);
        for p in &mut app.profiles {
            if p.name == options.profile {
                p.git_url.clone_from(&absolute);
            }
        }
    }
    app.current_profile.clone_from(&options.profile);
    let name = app.name.clone();
    let output = std::path::absolute(&options.output)?;
    let apps = output.join("data/apps");
    let destination = apps.join(&name);
    ensure!(
        !destination.try_exists()?,
        "Refusing to overwrite {}",
        destination.display()
    );
    fs::create_dir_all(&apps)?;
    let staging = tempfile::Builder::new().prefix(".p").tempdir_in(&output)?;
    path::set_staging_root(staging.path())?;
    pip_mirror::remember_original_pip_index_url();
    progress::set_listener(|app, message, _, _| eprintln!("[{app}] {message}"));
    tokio::runtime::Runtime::new()?.block_on(prepare(app, &options, output.join("cache/pip")))?;
    let source = path::get_app_base_path(&name);
    fs::rename(source, &destination)
        .with_context(|| format!("Cannot publish {}", destination.display()))?;
    println!("Prepared {} in {}", options.profile, destination.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_requires_command_profile_and_valid_tag() {
        let parse = |args: &str| Options::parse(args.split_whitespace().map(str::to_owned));
        for invalid in [
            "-p release",
            "-c setup",
            "-c start -p release",
            "-c setup -p release --setup-version main",
            "-c setup -p --output-dir demo",
        ] {
            assert!(parse(invalid).is_err(), "{invalid}");
        }
        let options = parse("-c setup -p Global --setup-version v1.0.0-beta.1").unwrap();
        assert_eq!(options.profile, "Global");
        assert_eq!(options.version.as_deref(), Some("v1.0.0-beta.1"));
    }
}
