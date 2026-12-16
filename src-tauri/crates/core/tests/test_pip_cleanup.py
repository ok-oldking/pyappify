"""Exercise package ownership using real, isolated wheel metadata."""
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))
import pip_cleanup


class CleanupTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.prefix = Path(temp.name).resolve()
        self.site = self.prefix / "Lib/site-packages"
        self.scripts = self.prefix / "Scripts"
        self.site.mkdir(parents=True)
        self.scripts.mkdir()

    def install(self, name, files=(), requires=()):
        info = self.site / f"{name}-1.0.dist-info"
        info.mkdir()
        metadata = f"Name: {name}\nVersion: 1.0\n"
        metadata += "".join(f"Requires-Dist: {dep}\n" for dep in requires)
        (info / "METADATA").write_text(metadata)
        for entry in files:
            path = self.site / entry
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(name)
        entries = [*files, f"{info.name}/METADATA", f"{info.name}/RECORD"]
        (info / "RECORD").write_text("".join(f"{entry},,\n" for entry in entries))
        return info

    def sync(self, old, new):
        pip_cleanup.cleanup(old, new, self.prefix, {self.site}, self.scripts)

    def test_replacement_shares_module_and_script(self):
        shared = ["cv2/core.pyd", "../../Scripts/tool.exe"]
        old = self.install("opencv_python", [*shared, "cv2/old.dll"])
        new = self.install("minimal", shared)
        user = self.site / "cv2/user.ini"
        user.touch()
        for _ in range(2):
            self.sync("OpenCV.Python==1.0  # old wheel", "minimal==1.0")
            self.assertFalse(old.exists())
            self.assertFalse((self.site / "cv2/old.dll").exists())
            self.assertTrue(new.exists())
            self.assertTrue(user.exists())
            for entry in shared:
                self.assertEqual((self.site / entry).read_text(), "minimal")

    def test_retained_packages_and_transitive_dependencies(self):
        keep = [self.install(name) for name in ("pip", "wheel", "setuptools", "user")]
        keep.append(self.install("lib", requires=["child"]))
        keep.append(self.install("child", requires=["lib"]))
        keep.append(self.install("app", requires=['lib; extra == "gui"']))
        stale = self.install("obsolete")
        self.sync("lib\nchild\npip\nwheel\nsetuptools\nobsolete", "app[gui]")
        self.assertTrue(all(path.exists() for path in keep))
        self.assertFalse(stale.exists())

    def test_empty_manifest_and_markers(self):
        stale = self.install("old")
        other = self.install("unrelated")
        self.sync('old\nunrelated; python_version < "2"', "")
        self.assertFalse(stale.exists())
        self.assertTrue(other.exists())

    def test_uncertain_inventory_preserves_packages(self):
        old = self.install("old")
        self.sync("old", "-r another.txt")
        self.assertTrue(old.exists())
        (old / "RECORD").unlink()
        self.sync("old", "")
        self.assertTrue(old.exists())

    def test_record_cannot_remove_interpreter_files(self):
        old = self.install("old", ["old.py", "../../python.exe"])
        self.sync("old", "")
        self.assertTrue((self.prefix / "python.exe").exists())
        self.assertTrue((self.site / "old.py").exists())
        self.assertTrue(old.exists())

    def test_locked_file_restores_already_staged_files(self):
        info = self.install("old", ["one.dll", "two.dll"])
        original = Path.rename
        calls = 0

        def lock_second(path, target):
            nonlocal calls
            calls += 1
            if calls == 2:
                raise PermissionError("locked DLL")
            return original(path, target)

        with patch.object(Path, "rename", lock_second):
            self.sync("old", "")
        self.assertEqual(calls, 3)
        self.assertTrue((info / "RECORD").exists())
        self.assertTrue((info / "METADATA").exists())
        self.assertTrue((self.site / "one.dll").exists())
        self.assertTrue((self.site / "two.dll").exists())
        self.assertFalse(list(self.prefix.glob(".prune-*")))

    def test_undeletable_staged_file_still_removes_package(self):
        info = self.install("old", ["old/core.dll", "old/__init__.py"])
        cache = self.site / "old/__pycache__"
        cache.mkdir()
        (cache / "__init__.cpython-312.pyc").write_text("bytecode")
        original = Path.unlink

        def mapped(path, *args, **kwargs):
            if path.parent.name.startswith(".prune-") and path.name == "0":
                raise PermissionError("mapped DLL")
            return original(path, *args, **kwargs)

        with patch.object(Path, "unlink", mapped):
            self.sync("old", "")
        self.assertFalse(info.exists())
        self.assertFalse((self.site / "old").exists(), "bytecode must not keep a namespace package")
        self.assertEqual(len(list(self.prefix.glob(".prune-*"))), 1)
        self.install("later")
        self.sync("later", "")
        self.assertFalse(list(self.prefix.glob(".prune-*")))


if __name__ == "__main__":
    unittest.main()
