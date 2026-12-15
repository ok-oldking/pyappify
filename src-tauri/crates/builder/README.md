# PyAppify package builder

Build one Windows profile from a Git repository. The builder produces the installation tree consumed by the packaging action. During the transition the 1.x launcher still has its original setup command.

From the repository root, build the tool and prepare a profile from an app's `pyappify.yml`.

```powershell
cargo build --locked --release --manifest-path src-tauri/Cargo.toml -p pyappify-builder
./src-tauri/target/release/pyappify-builder.exe -c setup -p release --app-root ../pyappify-action --output-dir ./src-tauri/target/sample
```

Choose a fresh output directory for each profile. Both directory arguments default to the current directory. The builder stages the files under the output directory, verifies the entry point, Python and pip, then moves the prepared tree into `data/apps/<name>`. It refuses to overwrite an existing installation. The pip cache under `cache/pip` can be reused.

- Use `--setup-version v1.2.3` for an exact tag, including a prerelease. Otherwise the builder uses the latest stable tag, the latest prerelease if no stable tag exists, or HEAD in a tagless repository.
- The selected revision supplies the profile settings when it has a `pyappify.yml`. Keep the profile name consistent between the source configuration and the selected revision. A local Git path is resolved relative to the app root.
- Specify Python 3.10 or newer. Pass `--python-archive <file>` to use a trusted cached Windows Python distribution with pip included. The archive must match the configured Python series and the layout used by the download table.
- The optional top-level `minimum_launcher_version` is checked against the 2.x workspace version. Build the launcher and builder from the same release.

## Test locally

The Windows smoke test uses Git and a stock Python 3.12 installation with pip. It builds a temporary repository and Python archive, runs the packaged scripts and checks that failed builds leave the destination untouched.

```powershell
cargo test --locked --manifest-path src-tauri/Cargo.toml --workspace
python src-tauri/crates/builder/tests/smoke.py src-tauri/target/release/pyappify-builder.exe
```
