# Plan for a direct-launch PyAppify 2.0

Status — Phase 1 in progress on `codex/direct-launch`. The existing Tauri launcher remains buildable during extraction. The [builder guide](../../src-tauri/crates/builder/README.md) covers the new command and tests.

This plan covers `pyappify` (Rust), `pyappify-python` (the PyPI package) and `pyappify-action` (packaging). The checkouts are siblings under `E:\projects`. Sections 1–6 govern implementation. Section 7 preserves the earlier evaluation for reference only.

## 1. User experience

Double-clicking the launcher starts the installed application and exits. A healthy launch shows no launcher UI, starts no updater and performs no network requests. A second launch focuses the running app. There is no tray, WebView2, Tauri runtime or resident launcher.

**The application owns update policy and presentation.** After startup it may call `pyappify-python` to list versions, show a custom prompt, offer the optional Tk manager, or do nothing. Neither Rust nor importing the Python package schedules checks. No launcher timer or background update process runs.

**Recovery is available without Python.** A separate Start menu shortcut opens `app.exe --repair`. An interrupted update opens the same recovery flow on the next normal start. Rust uses a small native Windows dialog for this exceptional path. See §3.5.

## 2. Decisions and proposed implementation

| ID | Decision | Status |
|---|---|---|
| D1 | Ship full packages only. Missing installation files lead to the full download page. Remove online installers and online archives. | Confirmed |
| D2 | Require Python 3.10+ for 2.x installations. Apps targeting 3.7–3.9 stay on launcher 1.x. Keep the existing 1.x Python client path working. | Confirmed |
| D3 | Identify the launcher as 2.x and advertise API capabilities separately. | Proposed contract |
| D4 | Retain the headless launcher API and response files. Use a short-lived process for each request. | Proposed contract |
| D5 | Use Inno Setup for 2.x full installers. Keep the old action path for 1.x. | Proposed, verify upgrade and signing first |
| D6 | Keep Git and pip updates. Preserve optional HTTP package updates for portable packages. | Confirmed |
| D7 | Applications choose if and when to check for updates via Python and may supply their own UI. | Confirmed |
| D8 | Separate the CI builder from the shipped launcher. | Confirmed |
| D9 | Support `minimum_launcher_version` and direct incompatible users to a full installer. Defer automatic launcher replacement. | Confirmed |
| D10 | One profile per full package. Defer runtime profile switching, including Tk controls, to a possible future Python feature. | Confirmed |
| D11 | Journal updates, recover interrupted operations, serialize installation changes and measure the §5 performance targets. | Confirmed |

The proposed implementation keeps the existing Rust `git2` engine and pip orchestration for installed apps. The native recovery UI and the transaction strategy below are design recommendations to validate during implementation.

| Component | Responsibility |
|---|---|
| Rust shared library | App and profile configuration, version rules, repository layout, Git, submodules, changelogs, pip invocation, mirrors and state |
| `app.exe` | Direct start, process coordination, headless requests, transactional updates, native repair and Windows integration |
| `pyappify-builder.exe` | CI-only Python download and extraction, repository preparation and initial dependency installation |
| `pyappify-python` | App-facing APIs, optional Tk UI, standalone Dulwich and portable package backends |
| `pyappify-action` | Build and signing coordination, running the builder, full installers, portable archives and optional update artifacts |

## 3. Contract

### 3.1 Launch and process ownership

1. Parse launcher options before starting the app. Resolve paths against the executable directory, use the working directory for app execution and log to `data/logs/`. Read the embedded or adjacent app configuration, installed state and installed working-tree settings. Keep the 1.x layout `data/apps/<name>/{python,repo,working,app.json}`.
2. Use a Windows named mutex keyed by the canonical installation path. Cover the launch check, spawn and process registration together. The update or repair worker holds exclusive ownership through every mutation and validation. After an abandoned mutex, inspect the journal before starting. A live update takes precedence over recovery. Additional starts focus the active UI or report that work is in progress.
3. Distinguish the application, optional Tk manager, worker and pip children. Record PID, process creation time and executable identity. Validate identity before focusing or stopping a process. The current directory-wide scan in `utils/process.rs` alone also matches the updater. Never terminate a process by a stale PID. Detect surviving children after worker failure before attempting recovery.
4. For a normal start, handle a pending transaction before testing package completeness. Then check installation, interpreter, entry point and launcher compatibility. Focus an existing app or spawn once, release the lock and exit. Redirect child output to a rotating file without a parent reader. Preserve profile admin settings, `use_pythonw`, Python scripts, executable entry points and arguments.
5. Keep desktop, Start menu and startup shortcuts pointing at the launcher. Only setup manages the desktop shortcut. Selecting **Create desktop shortcut** creates one link to the installed launcher. Clearing it leaves the desktop untouched. App startup must never create, rewrite or restore desktop links. Migrate old Python bootstrap links during setup when refreshing the corresponding shortcuts. Include **Repair** and a manual **Check for updates** shortcut in the Start menu where the manager is available. Do not change profiles via shortcuts.

### 3.2 Application environment and CLI

Build on `build_python_execution_environment` and `clear_python_envs`. Explicitly clear stale launcher variables inherited through a restart.

| Variable | 2.x behavior |
|---|---|
| `PYAPPIFY_VERSION` | Actual launcher version from the checked-out tag, including prerelease identifiers |
| `PYAPPIFY_LAUNCHER_API` | `1` for the supported launcher API, independent of product major version |
| `PYAPPIFY_PIP_INDEX_API` | `1` when supported |
| `PYAPPIFY_EXECUTABLE`, `PYAPPIFY_APP_JSON_PATH` | Absolute launcher and state paths |
| `PYAPPIFY_PID` | Unset. Disable 2.x launcher PID controls in the Python library. |
| `PYAPPIFY_UPGRADEABLE` | `1` for managed updatable installations and `0` for local snapshots without an update source |

Preserve `PYTHONPATH`, `PYAPPIFY_APP_VERSION`, `PYAPPIFY_APP_STARTING_VERSION`, `PYAPPIFY_UPDATE_NOTE`, `PYAPPIFY_APP_PROFILE`, `PYAPPIFY_LOCALE`, `PYTHONIOENCODING=utf-8`, `PYTHONUNBUFFERED=1` and `PYTHONNOUSERSITE=1` with their current meanings.

| Invocation | Behavior |
|---|---|
| `app.exe [args...]` | Direct launch. Preserve application arguments, including an explicit `--` separator for conflicting options. |
| `app.exe -c start ...` | Accept legacy startup shortcuts and existing `-a` and `-u` preferences. No flag triggers an automatic Rust update check. |
| `app.exe --update` | Explicitly request the optional Tk manager. Report missing manager support with a useful action. |
| `app.exe --repair` | Native diagnostics and repair, including when Tk or Python cannot load. |
| `--get-version-list`, `--update-to-version`, `--get-pip-index-url`, `--set-pip-index-url` | Preserve existing aliases, options, JSON results, errors and `--response-file`. Remove forwarding to a resident instance. |
| `app.exe -c setup` | Return an error pointing to the builder. No installation or Python download support in the shipped executable. |
| `pyappify-builder.exe -c setup -p <profile> [--setup-version <tag>]` | CI builds the complete profile tree using the original setup semantics. |

API requests run without modal dialogs. Preserve redirected stdout and write final responses even on failure. Keep logs separate. Define an opt-in progress channel and a durable job ID for async apply. An existing synchronous caller that would have to exit before apply gets an immediate actionable error through its response file. Other legacy clients receive a final result or error. A client using the new handoff can read the result on next start.

### 3.3 Application-controlled checks and optional Tk

- Provide version lists, notes, release filtering, pip index settings and explicit update requests through the Python API. The app chooses timing, threading, retries, notifications and consent. A list request never applies an update. Keep `MANUAL_UPDATE`, `AUTO_UPDATE` and `AUTO_UPDATE_PRE_RELEASE` as preferences the app can read. No implicit scheduling or mandatory Tk window.
- For a managed 2.x installation, use the advertised Rust API. Keep existing 1.x behavior without launching a probe that might open its UI. Keep the package backend for manifest-based portable archives and Dulwich for standalone Git installs. Distinguish a local snapshot with no origin from an updatable repository.
- Route Tk version listing, notes, mirrors and apply through the same selected backend. Today `_tk_updater.py` calls standalone functions directly. Do not require Dulwich for the Rust backend. Keep fixed profile selection from the installed package.
- For a new managed update, Rust preflights the target and acknowledges the handoff before the caller exits. Pass verified app identity, restart intent and original app arguments. Allow the app to close gracefully. If still running, stop before mutation and report the blocker. Never silently kill the caller or wait for a synchronous response from a process that must exit.
- Close the Tk process before modifying its own Python environment. The Rust worker can show native progress for an interactive handoff or write status for a custom client. A headless request stays headless. Honor the recorded restart request once after commit or verified automatic restoration, releasing the mutation lock first. Interactive repair instead waits for the user to choose **Start app**. Discard launcher-only flags such as `--update` and `--repair`. Avoid automatic retry loops.

### 3.4 Minimum launcher version

Add an optional top-level value to the app's `pyappify.yml`.

```yaml
minimum_launcher_version: "2.1.0"
```

Use semantic version ordering for the launcher, including prereleases. Absence means no extra minimum. Reject malformed values with the field name and reason. Apply the same check in three places.

1. The builder checks the exact app revision against the launcher being packaged.
2. The updater reads the target revision's configuration directly from Git before stopping the app, checking out files or running pip. If incompatible, leave the working installation untouched. Return a structured error with the installed and required versions and configured download URL so a custom UI can explain the next step.
3. Normal launch checks the installed revision locally. An incompatible installation offers **Download full installer** and **Close**. Use the installed app's trusted website if available, otherwise provide manual instructions. No automatic executable replacement.

Old 1.x launchers cannot enforce a field they do not understand. Document the manual upgrade path and test the last compatible app release before publishing incompatible tags.

### 3.5 Native repair UI

The shared recovery logic exposes available actions, progress and results through a platform-independent Rust interface. Keep dialog handles, button IDs and translated strings in the launcher adapter. Exercise the recovery logic with a test adapter that needs no display. Linux and macOS can supply their own adapters later.

For Windows, implement one small Rust dialog using [TaskDialogIndirect](https://learn.microsoft.com/en-us/windows/win32/api/commctrl/nf-commctrl-taskdialogindirect) with [command links and progress](https://learn.microsoft.com/en-us/windows/win32/api/commctrl/ns-commctrl-taskdialogconfig). Enable Common Controls v6 in the executable manifest. Keep resources in Rust, localize text and provide a `MessageBoxW` fallback with the log path. The dialog must render with the entire `python/` directory absent.

| Situation | What the user sees and can do |
|---|---|
| Normal launch, no journal | No dialog and no interpreter health probe on the startup path. |
| Interrupted update with a verified restore point | “The update to v1.3.0 was interrupted. Restore v1.2.0 to start the app again.” Offer **Restore previous version**, **View log**, **Close**. Closing preserves recovery state. |
| Manual repair or failed process creation | Check installation files, Git state, Python, pip and the optional updater. Show the problem and offer only applicable fixes. A missing optional manager alone must not block a healthy app. |
| Repair in progress | Show the current operation, such as “Restoring application files” or “Checking Python”. Use indeterminate progress when the total is unknown. Keep the dialog responsive and offer log access. |
| Repair succeeded | Show the verified version with **Start app** and **Close**. Never start twice. |
| Python cannot run and no usable backup exists, or the package is incomplete | Explain which component is missing. Offer **Download full installer**, **View log** and **Close**. The installer restores missing runtime files. |
| Repair failed | Give the failing step, a concise reason and log path. Offer **Retry** only for a safe repeatable step, plus **View log**, **Download full installer** when available, and **Close**. |

Run Git and subprocess work on a worker thread. Marshal progress to the dialog thread. Honor cancellation at safe boundaries and leave a recoverable journal on interruption. Keep logs accessible outside the working tree and redact credentials. Show a network warning before a repair that needs pip downloads. A missing or invalid website must never cause a silent exit.

A detached launcher cannot reliably diagnose a later app crash. Make the Repair shortcut available even when the app never shows a window. Do not treat an arbitrary application exit as permission to roll back.

### 3.6 State and transactional recovery

Rust owns managed version transitions. Both Rust and Python must preserve unknown `app.json` fields, serialize shared read-modify-write operations and atomically replace the file. Keep preference writes short and avoid blocking app shutdown on the update mutex. The builder must supply `name`, fully resolved nonempty `profiles`, `current_profile`, `installed` and `current_version`. Retain `app_starting_version`, `update_note`, `auto_start`, `update_method`, `update_state`, `update_target_version`, `update_error` and `last_start`. Never rely on persisted `running`.

Keep a separate durable journal such as `data/apps/<name>/update-transaction.json` outside Git and the interpreter. The journal is authoritative during recovery. Keep the existing `app.json` state values `idle`, `updating` and `failed` for compatibility. An illustrative journal during a dependency change follows.

```json
{
  "schema": 1,
  "id": "a0c25151-3c1c-4e87-8b86-d5d41aaa97a4",
  "phase": "installing_dependencies",
  "profile": "China",
  "previous_version": "v1.2.0",
  "previous_commit": "aabbccddeeff00112233445566778899aabbccdd",
  "target_version": "v1.3.0",
  "target_commit": "11223344556677889900aabbccddeeff00112233",
  "python_backup": "ready",
  "restart_requested": true
}
```

1. **Preflight.** Resolve immutable commits, protect the previous commit against pruning, check target compatibility, identify changes to requirements and pip arguments, and verify disk space. Save rollback metadata for the previous app state, profile and submodules. Reject incompatible runtime changes with a full installer recommendation.
2. **Prepare.** Under the installation lock, revalidate the running version and wait for managed processes to exit. Flush and atomically replace the journal before each destructive step. If dependencies can change, take a verified, independent backup of the bundled Python tree before pip runs. Keep the active interpreter at its original path. A hard link to a mutable file is insufficient. For code-only updates, skip this copy. If backup fails, stop before changing the active installation.
3. **Apply.** Record `checking_out` and then `installing_dependencies` as applicable. Reuse Rust Git checkout, submodule handling and pip mirror behavior. Preserve user-created files. Record worker and child ownership so a surviving pip process cannot race recovery.
4. **Validate and commit.** Check HEAD, submodules, entry point, interpreter and expected dependency health. Record `committing`, replace app state with the new version and notes, then mark `committed` before cleanup. A crash between these writes must be reconciled from the journal, recorded commits and validation results. A committed transaction only needs cleanup. Keep a result available for the next app start.
5. **Restore.** On failure or confirmed rollback, record `restoring`, restore the previous commit, submodules and saved Python tree if modified, and verify the old installation before setting it idle. Record each rename so recovery can repeat safely. Preserve the last good backup until verification succeeds. A failed restore blocks normal start and keeps diagnostic evidence. Never claim that a Git checkout alone undoes pip changes.
6. **Legacy recovery.** Detect 1.x `update_state` and `working/.pip_update_needed.tmp` without a new journal. Use a known local revision and the old profile's requirements when available. Explain when dependency repair requires network access. Offer a full reinstall if the prior environment cannot be verified. Do not manufacture a Python job file or retry the failed update on every launch.

Apply the same safeguards to mutating manual repairs. Recovery must work offline when the saved Git objects and Python backup are intact. Document the additional disk space and timing cost for large environments. This protocol covers managed Rust updates. Portable package and standalone updates retain their own recovery contracts.

## 4. Implementation phases

### Phase 1 — Shared Rust core and separate builder

**Inputs and files.** Start with `src-tauri/Cargo.toml`, `build.rs`, `src/{app,app_service,git,submodule,changelog,python_env,pip_mirror,config_manager,emitter}.rs` and `src/utils/`. Split into workspace crates for the core, launcher and builder. Keep a path mapping in the change description for action consumers.

- Separate Tauri commands and events from reusable Git, pip and configuration functions. Replace UI events with logging and progress callbacks. Keep tag ordering, tagless repositories, release retention, local snapshots, submodules, profile inheritance, mirrors and exact tag selection.
- Move Python download tables, extraction and setup into the builder. Keep pip subprocess invocation in shared code. The builder accepts the app root and output location explicitly, reuses the persistent cache and writes a complete 1.x-compatible layout. Keep the builder out of shipped packages.
- Enforce Python 3.10+ and minimum launcher version during packaging. Validate the final app requirements after installation, including compatibility with the requested Python client and Tk when offered. Detect conflicting client pins before publishing.

**Acceptance.** Run workspace tests and release builds. Inspect the launcher's Cargo dependency tree for accidental builder dependencies. Build both profiles from the sibling `pyappify-action` sample and a local tagged fixture. Verify the prepared version, bare repo, working files, profile settings and interpreter. Compare behavior with 1.x setup. The current `examples/` directory contains no runnable application.

### Phase 2 — Rust launch, transactions and recovery

**Files.** Launcher and core crates, Windows resource manifest, process and shortcut helpers, transaction and recovery tests. Preserve the ` (Admin)` suffix for elevated app shortcuts.

- Implement §§3.1–3.6. Retain headless responses, remove tray and single-instance forwarding, and replace broad process termination. Use a Windows GUI subsystem release binary with no console flash. Embed the app icon, version, DPI settings, Common Controls v6 and configurable UAC manifest.
- Write fault-injection tests for each phase, both sides of state replacement, interrupted restoration, out-of-space, damaged state and orphaned child processes. Test launch races, update versus repair, stale PID reuse, manager exit and exactly one restart.
- Verify native recovery in a disposable installation with broken Tk, missing pip, missing Python, a locked file, no network and a missing website. Check 1.x markers and the legacy non-bare repository layout.

**Acceptance.** A healthy compatible 1.x installation starts with the replacement executable even if it lacks the optional Tk updater. The existing `src-tauri/dev_cwd` sample exercises this case. Use a separate disposable copy for fault tests. A failed dependency change restores both code and the prior Python environment. Incompatible targets leave the running version usable. Record §5 measurements.

### Phase 3 — Python API and optional manager

**Files.** In `pyappify-python`, update `pyappify/{__init__,updates,launcher,app_config,versions,updater_ui,_tk_updater}.py`, related backend adapters, tests and usage documentation.

- Implement §§3.2–3.4. Document an app calling the API after its UI is ready, rendering custom version information and requesting an update explicitly. Also show the optional Tk route and a no-update app. Expose progress, errors, the installer requirement and completion status independently of Tk.
- Test 1.x, 2.x, old clients, missing environment variables, a plain checkout, a portable package and a local snapshot. Test stable and prerelease versions, response files, cancellation, app exit and restart arguments. Verify the Git manager never imports Dulwich for managed operations.
- Verify that importing the package and launching an app that never calls update APIs cause zero checks, regardless of saved preferences. Keep profile information readable. No runtime switcher.

**Acceptance.** Run `python -m unittest discover -s tests -p 'Test*.py' -v` with appropriate test dependencies. Exercise a custom UI with Tk unavailable and the Tk manager on a second fixture. Keep existing 1.x tests passing.

### Phase 4 — Installer and action

**Files.** In `pyappify`, add the installer script and build helper. In `pyappify-action`, update `index.js`, `build-config.js`, `setup-profile.js`, packaging helpers, tests, action metadata and documentation. Rebuild `dist/index.js`.

- Select 1.x or 2.x explicitly, including the second invocation of a signed build. Preserve pinned 1.x builds. Keep 2.x opt-in until release validation. Exclude prereleases from default resolution. The existing `git describe --tags --abbrev=0` alone does not guarantee this.
- Compile both Rust binaries with the selected version. Preserve app branding, icon, UAC, output names and `build_exe_only` signing flow. Reuse the signed launcher unchanged during packaging. Run the builder per profile. Preserve local-source and tagless builds, cache reuse, release notes, ZIP/7z and optional package update artifacts. Keep archive-specific updater behavior and the distinction between Git installs and manifest-based portable archives.
- Prototype a plain Inno Setup script using `ISCC.exe` for full packages. Detect the old NSIS installation location and uninstall entry, migrate safely and leave one uninstall entry. Keep writable install locations, path checks, languages, shortcut behavior, running-process handling and silent install support. Verify any legacy installer switches callers depend on. Preserve user files and preferences while updating managed version state.
- Test reinstall during an unfinished transaction. A successful repair install must retire stale recovery metadata only after verifying the replacement. Prevent recovery from subsequently restoring an older environment over the new install.
- Test both desktop checkbox states on a fresh install. Launch twice, then rename or delete the shortcut and launch again. Verify that the desktop stays as the user left it and no extra launcher link appears.

**Acceptance.** Run `npm test` and `npm run build`. Test fresh install, 1.x upgrade, 2.x reinstall, uninstall, custom paths, running app, rollback after failure and two-pass signing. Check the installed launcher hash against the signed input. Compare installer size and build time with the current NSIS build for a large profile. No online installer, online zip, WebView2 or builder executable ships with 2.x.

### Phase 5 — Remove the frontend and update CI

**Files.** Remove the old React/Vite frontend, Tauri configuration, capabilities, obsolete installer template and frontend build dependencies from this repo. Update `.github/workflows/{check,build}.yml`, Rust manifests and README. Preserve unrelated user files.

**Acceptance.** Run `cargo fmt --all --check`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and release builds from the Rust workspace. Dry-run packaging with the Phase 4 helper and an explicit app fixture. Verify that action and release builds report the same launcher version. Document app-controlled updates, repair, compatibility, full-package installation and the migration path. Node remains part of the separate JavaScript action.

### Phase 6 — Release with explicit approval

Require user approval before each publication or tag. The proposed sequence is to publish the backward-compatible Python client, make the dual-version action available with safe defaults, then test an explicitly pinned 2.x launcher prerelease. In `ok-wuthering-waves`, update both action references, both launcher pins and the resolved Python requirements together. Verify both profiles and the signed build before promoting stable 2.x. Agree separately on when unpinned consumers move to 2.x. No release is part of this plan edit.

## 5. Performance targets

| Metric | Engineering target | Measurement |
|---|---|---|
| Added launch latency | < 150 ms | Compare time to the first line of the same instrumented script against direct Python launch. Report median and p95 for warm and cold starts separately. |
| Launcher memory after handoff | 0 MB resident | Verify that the launcher exits and leaves no process or tray helper after ordinary startup. |
| Shipped launcher | < 5 MB | Record the actual release executable size with Git linked. Report builder and installer sizes separately. |
| Blocking network requests at startup | 0 | Test offline and record network activity before the app opts into any check. |
| Idle background processes | 0 | Inspect the process tree after handoff and again after an update or repair completes. |
| WebView2 and Node dependencies in the Rust build | None | Build from a clean Windows runner and inspect runtime dependencies. |

Use the same machine, interpreter, profile, arguments and logging settings for both latency measurements. Record the hardware, trial count and build revision. Also measure update duration, backup cost and peak free-space requirement on a large profile. Report the actual results separately from these targets.

## 6. Review checklist

- [ ] The application controls all automatic checks. Both custom UI and optional Tk operate through the documented API.
- [ ] Launcher, builder and Python client agree on version, compatibility, profile, state ownership, responses and restart semantics.
- [ ] The native Repair flow works when the interpreter cannot start. Recovery never launches a partially updated app.
- [ ] Crash tests demonstrate restoration of code and dependencies, including a second interruption during rollback.
- [ ] Concurrent requests cannot start duplicate apps or mutate the same installation twice.
- [ ] Installer migration, portable updates, pinned 1.x and signed 2.x builds have been exercised.
- [ ] Record the commands, actual test outcomes and §5 measurements. Explain any missed target.
- [ ] Preserve uncommitted work. No tags, publishing or external releases without approval.

---

## 7. Evaluation: drop git + pip, keep only HTTP package updates (D6) — rejected

**Outcome (2026-12-15): rejected by the user. git + pip stay.** Agents must not act on §7.3. The evaluation is kept so reviewers know the alternative was considered and why the remaining risks (Dulwich speed, pip failures on user machines, Python ≥ 3.10) are accepted.

### 7.1 What already exists

pyappify-python already has a complete update path that needs neither git nor pip on the user's machine:

- `package_update.py`: reads `data/apps/<name>/pyappify-package.json` (version, update sources, size + sha256 of every file), lists versions from GitHub releases, an HTTP folder or MirrorChyan, and downloads either a MirrorChyan incremental package or only the changed files of the full zip through HTTP range requests (`package_range.py`).
- `package_apply.py`: after the app exits, checks the base, writes changed files, deletes removed ones, verifies sha256, relaunches.
- pyappify-action `update-package.js` (`package_update: true`) already builds `<app>-<platform>-<profile>-update.json` and `...-full-<version>.zip` per release.

So D6 means deleting a path, not building one.

### 7.2 Assessment

Benefits:

- **One update mechanism instead of three** (Rust git+pip, Python Dulwich+pip, Python packages). `standalone.py`, `standalone_updater.py`, `pip_index.py` and the pip-mirror UI leave the shipped path; the Rust side is already free of them under D1.
- **What CI tested is what users run.** pip resolution on user machines (mirror lag, missing wheels, network failures — the reason `pip_mirror.rs`/`pip_index.py` exist) disappears. Dependency changes arrive as files like any other.
- **D2 goes away.** `package_update` uses only the standard library (urllib, zipfile, hashlib), so apps can stay on Python 3.7–3.9; Dulwich is no longer needed.
- **Smaller packages.** No bare `repo/` with tag history inside `data/`.
- **The launcher exe updates itself** as just another file in the package (it is not running while `package_apply` runs, since 2.x exits after starting the app).
- **Unchanged files are never downloaded** (sha256 diff + range requests), so a code-only update is about as small as a git fetch.

Costs and things to check before adopting:

1. **Hosting limits.** GitHub release assets are limited to 2 GiB per file. A CUDA/torch profile's full zip can exceed that. Check the largest current full package (ok-wuthering-waves, every profile). If a profile exceeds it, that profile needs the HTTP source (own server/CDN) or a split package format.
2. **A free source that works in China.** GitHub downloads are slow there; MirrorChyan needs a paid CDK. Today pip uses Chinese PyPI mirrors for free. Decide the free fallback: an `http` source on a domestic host (e.g. the cnb.cool / ModelScope mirrors already used for Python downloads). Note the `http` source only serves the **latest** index, so version lists and downgrades through it are limited to what that folder holds.
3. **Downgrades and test versions.** Downgrades are limited to versions whose full zips are still hosted (the `keep_releases` equivalent is "how many releases keep their assets"). Branch and PR test versions (`local/<branch>`, `pr/<n>`) are gone for users; developers keep them by running from a plain git clone, where `standalone` can stay as a dev-only extra (`pyappify[standalone]`), not shipped in packages.
4. **CI cost.** Every release builds one full package per profile (already true for full packages) plus the index. No change for apps already on `package_update: true`.
5. **Migration of existing git installs.** Existing 1.x users have `repo/` + `working/` and no `pyappify-package.json`. Their first package update finds no matching manifest and downloads the full package once. The last git-based release must ship a pyappify-python that understands packages; then `repo/` can be removed by `remove_leftovers`.
6. **Apply safety.** Verify that `package_apply` survives a crash mid-apply (staging under `.update/`, resumable job file) as well as the git path did (pip-sync marker + checkout rollback). Add a test that kills the applier between writes and checks the next start recovers.

**Recommendation at the time: adopt D6**, provided item 1 and item 2 have an answer for every app you ship (largest package under 2 GiB on GitHub or an HTTP host, and a free domestic source). It fits D1 (everything packaged) and removes the largest and most failure-prone code on both sides.

### 7.3 Plan changes if D6 had been adopted (not applied)

- §1: the Tk updater uses the package backend only; no git, no pip, no pip-mirror setting. Update-source choice (GitHub / HTTP / MirrorChyan + CDK) replaces the pip-mirror choice in the Tk manager.
- §3.1: drop `PYAPPIFY_REPO_PATH`; add `PYAPPIFY_PACKAGE_DIR` (already read by `package_update`). Version comes from `pyappify-package.json`.
- §3.2: with launcher 2.x, `package_update.is_package_install()` must be true; the backend is always `package_update`. Launcher 1.x behaviour unchanged.
- §3.4: `current_version` is read from `pyappify-package.json`, not `app.json`; `app.json` keeps only profile/auto-start/update-method preferences.
- D2: removed (Python 3.7+ again).
- Phase 1: tasks 1–4 target `package_update` instead of `standalone`; task 5 (profile switch) becomes "download the other profile's full package"; task 6 unchanged.
- Phase 1c: dropped. CI builds `data/` without a repository on the user side: the action copies the checked-out tag into `working/` (no `repo/`), installs requirements into the bundled Python, and writes `pyappify-package.json` (`update-package.js` already does the manifest).
- Phase 2/5: `package_update: true` becomes the only mode for 2.x builds; the action fails the build if a profile's full zip exceeds the configured source's per-file limit.
- New migration task (pyappify-python, last 1.x-compatible release): when running under launcher 1.x with a package available, switch the install to packages on the next update.
