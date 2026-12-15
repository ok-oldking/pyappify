"""Offline Windows end-to-end test using the runner's stock CPython and a local Git origin."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


def runtime_zip(archive):
    root = Path(sys.base_prefix)
    with zipfile.ZipFile(archive, "w") as z:
        for pattern in ("python*.exe", "python*.dll", "vcruntime*.dll", "DLLs/*",
                        "Lib/**/*.py", "Lib/site-packages/pip/**/*"):
            for file in root.glob(pattern):
                rel = file.relative_to(root)
                if not file.is_file() or "__pycache__" in rel.parts:
                    continue
                if "site-packages" in rel.parts:
                    if "pip" not in rel.parts or pattern == "Lib/**/*.py":
                        continue
                z.write(file, rel)


def test(builder, base):
    origin = base / "app source"
    origin.mkdir()
    root = base / "package"
    root.mkdir()
    archive = base / "cpython.zip"
    runtime_zip(archive)

    def git(*args):
        subprocess.run(["git", "-c", "user.name=Builder Test", "-c", "user.email=test@example.invalid",
                        "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", *args],
                       cwd=origin, check=True, capture_output=True)

    def build(folder, profile="debug", version=None, expected_error=None):
        dest = base / folder
        cmd = [builder, "-c", "setup", "-p", profile, "--output-dir", dest,
               "--app-root", root, "--python-archive", archive]
        if version:
            cmd.extend(["--setup-version", version])
        previous = (dest / "data/apps/sample/app.json")
        before = previous.read_bytes() if previous.exists() else None
        result = subprocess.run(cmd, cwd=base, capture_output=True, text=True,
                                encoding="utf-8", errors="replace", timeout=90,
                                env=dict(os.environ, PYAPPIFY_AUTO_PIP_INDEX="0", PIP_NO_INDEX="1"))
        app = dest / "data/apps/sample"
        if expected_error:
            assert result.returncode and expected_error in result.stderr, result.stderr
            if before is None:
                assert not app.exists()
            else:
                assert previous.read_bytes() == before
        else:
            assert result.returncode == 0, result.stderr
            assert (app / "repo/HEAD").is_file() and not (app / "working/.git").exists()
            state = json.loads((app / "app.json").read_text(encoding="utf-8"))
            assert state["installed"] and state["current_profile"] == profile
            assert state["profiles"][1]["requires_python"] == series
            assert not (app / "working/.pip_update_needed.tmp").exists()
            actual = subprocess.check_output([app / "python/python.exe", "main.py"],
                                             cwd=app / "working", text=True)
            assert actual.strip() == state["current_version"], state
        assert not list(dest.glob(".p??????"))
        if not expected_error:
            return state["current_version"]

    series = f"{sys.version_info.major}.{sys.version_info.minor}"
    config = f"""name: sample
profiles:
  - name: release
    git_url: "../app source"
    main_script: main.py
    requires_python: "{series}"
    requirements: requirements.txt
    pip_args: --no-index
  - name: debug
    use_pythonw: true
"""
    (root / "pyappify.yml").write_text(config)
    git("init", "-q")
    (origin / "requirements.txt").write_text("# pip must run without the network\n")
    for tag, extra in [("v1.0.0", ""), ("v1.1.0-beta.1", ""),
                       ("v2.0.0-beta.1", 'minimum_launcher_version: "99.0.0"\n')]:
        (origin / "pyappify.yml").write_text(extra + config)
        (origin / "main.py").write_text(f"print('{tag}')\n")
        git("add", ".")
        git("commit", "-qm", tag)
        git("tag", tag)
    assert build("stable") == "v1.0.0"
    assert build("beta", "release", "v1.1.0-beta.1") == "v1.1.0-beta.1"
    build("stable", expected_error="Refusing to overwrite")
    build("bad-profile", "absent", expected_error="Profile 'absent' not found")
    build("incompatible", version="v2.0.0-beta.1", expected_error="requires launcher 99.0.0")
    build("bad-tag", version="v9.9.9", expected_error="Cannot prepare requested tag 'v9.9.9'")
    (origin / "pyappify.yml").write_text(config.replace(series, "3.9"))
    git("commit", "-qam", "obsolete python")
    git("tag", "v2.0.0")
    build("too-old", expected_error="needs Python 3.10")
    git("tag", "-d", "v1.0.0", "v1.1.0-beta.1", "v2.0.0-beta.1", "v2.0.0")
    (origin / "pyappify.yml").write_text(config)
    (origin / "main.py").write_text("import json; print(json.load(open('../app.json'))['current_version'])")
    git("commit", "-qam", "no tags")
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=origin, text=True).strip()
    assert build("tagless") == head[:7]
    print("Offline builder smoke test passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pyappify smoke ") as directory:
        test(Path(sys.argv[1]).resolve(strict=True), Path(directory))
