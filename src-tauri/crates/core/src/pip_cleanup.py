"""Run under the bundled interpreter after pip has installed the new requirements."""
import json
import os
from pathlib import Path
import re
import shutil
import sys
import sysconfig
from importlib import metadata
from tempfile import mkdtemp

from pip._vendor.packaging.requirements import Requirement
from pip._vendor.packaging.utils import canonicalize_name


def requirements(text):
    """Return active names and extras. Unsupported pip syntax disables pruning."""
    result = {}
    for line in text.lstrip("\ufeff").splitlines():
        line = re.sub(r"\s+#.*", "", line).strip()
        if not line or line.startswith("#"):
            continue
        req = Requirement(line)
        if req.marker is None or req.marker.evaluate({"extra": ""}):
            result.setdefault(canonicalize_name(req.name), set()).update(req.extras)
    return result


def obsolete(before, after, installed):
    # A former direct requirement may now be needed indirectly. Follow active
    # dependencies, including extras, from every distribution we are keeping.
    removed = (before.keys() - after.keys()) & installed.keys()
    removed.difference_update({"pip", "setuptools", "wheel"})
    if not removed:
        return set()
    pending = [(name, "") for name in installed.keys() - removed]
    pending.extend((name, extra) for name, extras in after.items() for extra in extras)
    seen = set()
    while pending and removed:
        name, extra = pending.pop()
        if (name, extra) in seen or name not in installed:
            continue
        seen.add((name, extra))
        removed.discard(name)
        for spec in installed[name].requires or ():
            req = Requirement(spec)
            if req.marker is None or req.marker.evaluate({"extra": extra}):
                dep = canonicalize_name(req.name)
                pending.append((dep, ""))
                pending.extend((dep, e) for e in req.extras)
    return removed


def exclusive_files(installed, removed, roots):
    # Replacements with different distribution names can own the same files.
    # pip uninstall would also delete the new distribution's copies.
    stale, keep = set(), set()
    for name, dist in installed.items():
        files = dist.files
        if files is None:
            raise ValueError(f"missing file inventory for {name}")
        paths = stale if name in removed else keep
        for entry in files:
            path = Path(os.path.abspath(dist.locate_file(entry)))
            paths.add(path)
    for path in stale - keep:
        if not path.is_file():
            continue
        if path.resolve() != path or not any(root in path.parents for root in roots):
            raise ValueError(f"unsafe package path {path}")
        yield path


def remove_files(files, prefix, roots):
    # Stage files on the same volume so a locked DLL can be rolled back.
    for stale in prefix.glob(".prune-*"):
        shutil.rmtree(stale, ignore_errors=True)  # left by an earlier run that could not delete
    tmp = Path(mkdtemp(dir=prefix, prefix=".prune-"))
    moved = []
    try:
        for path in files:
            saved = tmp / str(len(moved))
            path.rename(saved)
            moved.append((path, saved))
    except OSError as error:
        # If restoration itself fails, leave the staging files for recovery.
        for path, saved in reversed(moved):
            saved.rename(path)
        tmp.rmdir()
        print(f"Skipping dependency cleanup: {error}")
        return False
    # Every file is out of the environment now. One that is still mapped (a DLL that was
    # renamed while loaded) cannot be deleted yet: the next cleanup removes the folder.
    for _, saved in moved:
        try:
            saved.unlink()
        except OSError:
            pass
    try:
        tmp.rmdir()
    except OSError:
        pass
    directories = {path.parent for path in files}
    for path in files:
        if path.suffix == ".py":
            # Bytecode next to a removed module keeps an otherwise empty package importable
            # as a namespace package. RECORD does not always list it.
            cache = path.parent / "__pycache__"
            for compiled in cache.glob(f"{path.stem}.*.pyc"):
                try:
                    compiled.unlink()
                except OSError:
                    pass
            directories.add(cache)
    for directory in sorted(directories, key=lambda d: len(d.parts), reverse=True):
        while directory not in roots and any(root in directory.parents for root in roots):
            try:
                directory.rmdir()
            except OSError:
                break  # Nonempty directories can contain user data.
            directory = directory.parent
    return True


def cleanup(old_text, new_text, prefix, libraries, scripts):
    roots = libraries | {scripts}
    if any(prefix not in root.parents for root in roots):
        raise RuntimeError("Expected package paths inside the bundled Python environment")
    try:
        before, after = requirements(old_text), requirements(new_text)
        if before.keys() <= after.keys():
            return
        installed = {}
        for dist in metadata.distributions(path=list(libraries)):
            if not dist.metadata.get("Name"):
                raise ValueError("missing distribution name")
            name = canonicalize_name(dist.metadata["Name"])
            if name in installed:
                raise ValueError(f"duplicate distribution {name}")
            installed[name] = dist
        removed = obsolete(before, after, installed)
        if not removed:
            return
        files = list(exclusive_files(installed, removed, roots))
    except ValueError as error:
        print(f"Skipping dependency cleanup: {error}")
        return
    if remove_files(files, prefix, roots):
        print("Removed obsolete dependencies: " + ", ".join(sorted(removed)))


if __name__ == "__main__":
    prefix = Path(sys.prefix).resolve()
    paths = sysconfig.get_paths()
    libraries = {Path(paths[key]).resolve() for key in ("purelib", "platlib")}
    if prefix != Path(sys.argv[1]).resolve():
        raise RuntimeError("Expected the app's bundled Python environment")
    cleanup(*json.load(sys.stdin.buffer), prefix, libraries, Path(paths["scripts"]).resolve())
