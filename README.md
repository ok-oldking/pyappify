# PyAppify

A modern Python packaging tool that turns one Python project into a distributable, self-updating application, inspired by `uv`. It solves many common drawbacks found in tools like PyInstaller and Nuitka.
![img.png](readme/img_1.png)
## Features

*   **Lightweight Launcher**: The GUI launcher is built in Rust and is only ~3MB zipped.
*   **Dynamic Setup**: On first launch, the application clones your code from a Git repository, downloads an isolated Python environment, and installs dependencies using `pip`.
*   **Universal Compatibility**: Supports all Python libraries without special configuration.
*   **Focused App Management**: Each launcher manages one embedded application, with Git- and `pip`-backed upgrades, downgrades, and auto-generated update notes.
*   **Blazing-Fast Updates**: Typical incremental take about one second.
*   **Multiple Profiles**: Define and allow users to switch between different application profiles (e.g., CPU vs. CUDA versions) with unique entry points and dependencies.
*   **CI/CD Integration**: A dedicated GitHub Action can pre-build a full package with all dependencies included for offline distribution.
*   **Aniti-Virus Friendly**: No large exe like pyinstaller which could cause the windows defender to delete, use the nsis setup packaging. 

## Quick Start: Prebuilt Launcher

This method distributes the lightweight `PyAppify` launcher. The launcher will then download your application and its dependencies on the user's machine.

1.  Download the latest `pyappify` executable from the project's [Releases page](https://github.com/ok-oldking/pyappify/releases).
2.  Modify the `pyappify.yml` file according to your python project.

```yaml
# pyappify.yml
name: "pyappify-sample" # English only
icon: "" # Optional image path relative to the app working directory, for example "assets/icon.png".
website: "https://example.com/downloads" # Optional website opened by clicking the app title and shown after a failed upgrade.
keep_releases: 30 # Optional. Keep only the 30 newest releases (and newer prereleases) in the app's git repository: new installs make a shallow clone, updates fetch only those tags. Omit to keep all.
profiles:
  - name: "release" 
    git_url: "https://github.com/ok-oldking/pyappify-action.git" # The repo url to clone. Its version tags are the versions (see Version tags); semver is recommended.
    main_script: "main.py" # If ending with .py, will use python venv to run. Otherwise, will search in the working dir and the venv's Script/bin path.
    requires_python: "3.12" # Supports python 3.7 - 3.13.
    requirements: "requirements.txt"  # Supports a requirements.txt file or pyproject.toml like .[dev,docs].
    pip_args: "--no-deps --index-url https://mirrors.cloud.tencent.com/pypi/simple" # Optional pip arguments; use --no-deps to skip dependency installation.

  - name: "debug" # Optional Another profile.
    main_script: "main_debug.py" # You can omit other properties; they will default to the values from the first profile.
    pip_args: "-i https://mirrors.aliyun.com/pypi/simple" # Optional pip arguments.
```

`pip_args` accepts arguments passed directly to `pip install`. For example, set
`pip_args: "--no-deps"` when packages listed in the requirements file should be
installed without their dependencies.

When a managed Git update changes a profile's requirements file, PyAppify
installs the new dependencies first. It then removes distributions dropped
from the previous file, preserving packages still required by installed
dependencies and files shared with replacement wheels. For example, a switch
from `opencv-python` to `ok-opencv-minimal` keeps the replacement's `cv2` files.

Cleanup compares directly listed requirements in flat `.txt` files. It skips
pruning for project installs such as `.[dev]`, nested requirements, unsupported
pip directives, or incomplete file inventories. Unrelated packages and the
bundled pip, setuptools and wheel tools are preserved.

3. You can test the launcher by double-clicking the pyappify.exe and install python with the GUI. You can then package the files for offline or online distribution.

* pyappify.yml (Required, You project config.)
* pyappify.exe (You can rename it to your app name.)
* data (python, venv, dependencies, git repo, include if you want the offline full package.)
* logs(pyappify logs and your console log, auto rotate, can be deleted.)
* cache(pip cache etc, can be deleted.)

For compatibility with existing installations, application state remains under `data/apps/<app-name>/`. Other directories already present under `data/apps/` are left untouched, but the launcher loads only the application embedded in its `pyappify.yml`.


## Quick Start: Pre-packaged Release with GitHub Actions

This method uses the PyAppify GitHub Action to bundle the launcher, your code, and all dependencies into a single distributable zip file. This is ideal for users who need a fully offline installation.

### Prerequisites

1.  A `pyappify.yml` file in the root of your repository, configured for your project.
2.  (Optional) An `icons` directory in your repository root containing `icon.ico` and `icon.png` for custom application icons.

### Workflow Example

refer to the docs at [https://github.com/ok-oldking/pyappify-action](https://github.com/ok-oldking/pyappify-action)

## Update notes

By default, a version's update notes are the commit messages since the previous version. For curated notes in the user's language, keep changelogs at the root of the app repository:

```text
CHANGELOG.md          English, and the fallback for other languages
CHANGELOG.zh-CN.md    also zh-TW, es, ja, ko
```

```markdown
# Changelog

## v1.4.0 (2026-11-12)
- Added a dark theme
- Fixed a crash when a folder name
  contained emoji
```

`## <tag>` starts a version (`[v1.4.0]` and `1.4.0` also match the tag `v1.4.0`, the tag's name prefix is ignored, so `## 1.4.0` matches `release-v1.4.0`; text after it is ignored), `- ` starts a note, and an indented line continues it. Other lines are ignored.

The changelogs are read from the version being installed. When it has an entry in the user's language or in English, the notes are the entries of every version the update brings in, each in the user's language or else English. Otherwise, as for branches and pull requests, they are commit messages. pyappify-python's standalone updater reads the same files the same way.

[examples/claude-skills/release-changelog](examples/claude-skills/release-changelog/SKILL.md) is a Claude Code skill that writes and translates the entry when you tag a release; copy it to `.claude/skills/` in your app's repository.

## Version tags

A tag is a version when it has the form `[prefix] [v] N[.N[.N[.N]]] [prerelease word [number]]`; other tags are ignored. The same rules are used by pyappify-action and the `pyappify` Python package.

- An optional name prefix ending in `-`, `_` or `/` (`release-1.2.0`, `app-v1.2.0`, `app/v1.2.0`) is ignored when comparing.
- One to four number parts (`v1.2`, `v1.2.3.4`, `2026.11.17`); missing parts count as `0`. A single number needs the `v` (`v5`, `app-v5`).
- An optional prerelease word and number, with or without `-`, `.` or `_`, in any case: `1.2.3-beta.2`, `1.2.3b2`, `1.2.3rc1`, `1.2.3-preview`, `1.2.3.dev4`.

Oldest first: `dev` < `alpha` (`a`) < `beta` (`b`) < any other word < `rc` (`c`, `pre`, `preview`) < release < `post`. Versions with a prerelease word other than `post` are test versions.

If the repository has no version tags, its versions are the 30 most recent commits of the default branch, newest first, named by their 7-character hash. All of them count as releases, so the update modes update to the newest commit.

## Startup arguments

Installer builds can prepare an exact application tag, including a prerelease:

```text
pyappify.exe -c setup -p China --setup-version v3.7.14-beta.5
```

The requested tag is fetched and checked out before copying the application files
or installing its Python dependencies. A missing tag fails setup. Omitting
`--setup-version` keeps the normal latest stable behavior. This option requires
PyAppify v1.2.4 or newer and applies only to the headless setup command.

PyAppify checks the repository for newer release tags when it starts. Manual-update mode shows a desktop notification when a newer release is available; automatic modes notify and then update before starting the application.

Automatic application startup waits 10 seconds. Turning off **Auto Start** during that window cancels the pending start.

The startup behavior can be overridden for the current launcher process without changing `app.json`:

```text
pyappify.exe -c start --auto-start true --update-method auto
```

Supported options:

* `-a, --auto-start <true|false>` temporarily overrides Auto Start. `-c start` implies `true` when this option is omitted.
* `-u, --update-method <manual|auto|auto-pre-release>` temporarily overrides the update method.
* `--update-to-version <version>` (also `--update_to_version`) starts the launcher, stops the managed Python process if it is running, and updates the application to the requested tag. If the launcher is already running, the request is forwarded to that process.

Version history is available as a headless JSON command:

```text
pyappify.exe --get-version-list --number-versions 10 --release-only true
```

`number_versions` defaults to `10`, and `release_only` defaults to `true`. Hyphenated and underscored spellings are accepted. Each returned entry contains `version`, `previous_version`, and `update_note`: the version's notes from the app's changelogs in the launcher's language (see [Update notes](#update-notes)), or else the commits between that version and the preceding filtered version. Entries with changelog notes also have `localized_notes`, the notes in every language. Use `--release-only false` (or `--include-prerelease`) to include prerelease tags.

The equivalent environment variables are `PYAPPIFY_AUTO_START` and `PYAPPIFY_UPDATE_METHOD`. Command-line options take precedence. These overrides apply only to the current run and are never written to the saved configuration.
