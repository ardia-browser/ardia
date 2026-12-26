import contextlib
import importlib.util
import io
import pathlib
import subprocess
import sys
import tempfile
import unittest

ENGINE = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ENGINE))
sys.path.insert(0, str(ENGINE.parent / "lib"))
import scratch_git  # noqa: E402,F401

spec = importlib.util.spec_from_file_location("roll_check", ENGINE / "roll-check.py")
roll = importlib.util.module_from_spec(spec)
spec.loader.exec_module(roll)

LINES = [f"line {n}\n" for n in range(1, 41)]


def text(**changes):
    lines = list(LINES)
    for key, value in changes.items():
        lines[int(key[1:]) - 1] = value
    return "".join(lines).encode()


class Step:
    kind = "chromium"

    def __init__(self, patch):
        self.patch, self.name = str(patch), patch.name

    def paths(self):
        return [(line[6:], False) for line in pathlib.Path(self.patch).read_text().splitlines() if line.startswith("+++ b/")]


class Fixture(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="ac-roll-test-")
        self.addCleanup(folder.cleanup)
        self.dir = pathlib.Path(folder.name)
        self.old, self.new = self.dir / "old", self.dir / "new"

    def step(self, name, before, after, path="ui/a.cc"):
        for side, data in (("a", before), ("b", after)):
            roll.write(self.dir / "diff", f"{side}/{path}", data)
        diff = subprocess.run(["git", "diff", "--no-index", "--no-prefix", f"a/{path}", f"b/{path}"], cwd=self.dir / "diff",
                              capture_output=True).stdout
        (self.dir / name).write_bytes(diff)
        return Step(self.dir / name)

    def trees(self, old, new, path="ui/a.cc"):
        roll.write(self.old, path, old)
        roll.write(self.new, path, new)


class Merge(unittest.TestCase):
    def test_changes_in_different_places_both_stay(self):
        merged, conflicts = roll.merge(text(l5="helium\n"), text(), text(l30="chromium\n"))
        self.assertEqual((merged, conflicts), (text(l5="helium\n", l30="chromium\n"), 0))

    def test_the_same_line_is_a_conflict(self):
        self.assertEqual(roll.merge(text(l5="helium\n"), text(), text(l5="chromium\n")), (text(l5="chromium\n"), 1))

    def test_an_unchanged_side_never_conflicts(self):
        self.assertEqual(roll.merge(None, None, b"new"), (b"new", 0))
        self.assertEqual(roll.merge(b"\0ours", b"\0base", b"\0base"), (b"\0ours", 0))
        self.assertEqual(roll.merge(b"\0ours", b"\0base", b"\0theirs"), (b"\0theirs", 1))


class Carry(Fixture):
    def test_a_patch_that_only_moves_applies_as_it_is(self):
        self.trees(text(), b"added\n" + text())
        self.assertEqual(roll.carry(self.step("p.patch", text(), text(l20="ours\n")), self.old, self.new, set()), (None, []))
        self.assertEqual(roll.read(self.new, "ui/a.cc"), b"added\n" + text(l20="ours\n"))

    def test_changed_context_needs_a_refresh(self):
        self.trees(text(), text(l18="chromium\n"))
        self.assertEqual(roll.carry(self.step("p.patch", text(), text(l20="ours\n")), self.old, self.new, set()), ("refresh", []))
        self.assertEqual(roll.read(self.new, "ui/a.cc"), text(l18="chromium\n", l20="ours\n"))

    def test_a_conflict_is_reported_once_and_not_for_the_patches_after_it(self):
        self.trees(text(), text(l20="chromium\n"))
        first = self.step("first.patch", text(), text(l20="ours\n"))
        second = self.step("second.patch", text(l20="ours\n"), text(l20="ours\n", l22="more\n"))
        self.assertEqual(roll.carry(first, self.old, self.new, set()), ("conflict", ["ui/a.cc: 1 conflict"]))
        self.assertEqual(roll.carry(second, self.old, self.new, set()), (None, []))

    def test_a_file_chromium_removed_is_gone(self):
        self.trees(text(), None)
        step = self.step("p.patch", text(), text(l20="ours\n"))
        self.assertEqual(roll.carry(step, self.old, self.new, {"ui/a.cc"}), ("gone", ["ui/a.cc"]))

    def test_a_patch_that_fails_on_the_pinned_base_stops_the_run(self):
        self.trees(text(l20="other\n"), text())
        with self.assertRaisesRegex(roll.series_base.Problem, "p.patch doesn't apply to the pinned base"):
            roll.carry(self.step("p.patch", text(), text(l20="ours\n")), self.old, self.new, set())


class MoveBase(Fixture):
    def test_helium_s_changes_stay_and_its_conflicts_are_listed(self):
        before, after = self.dir / "before", self.dir / "after"
        for path, helium, chromium in (("kept", text(l5="helium\n"), text(l30="chromium\n")),
                                       ("clash", text(l5="helium\n"), text(l5="chromium\n")), ("removed", text(), None)):
            roll.write(self.new, path, helium)
            roll.write(before, path, text())
            roll.write(after, path, chromium)
        roll.write(self.new, "helium_only", b"helium")
        found = roll.move_base(self.new, before, after, ["kept", "clash", "removed", "helium_only", "absent"])
        self.assertEqual(found, ({"clash": 1}, {"removed"}))
        self.assertEqual(roll.read(self.new, "kept"), text(l5="helium\n", l30="chromium\n"))
        self.assertEqual(roll.read(self.new, "helium_only"), b"helium")
        self.assertIsNone(roll.read(self.new, "removed"))


class StageChromium(Fixture):
    def remote(self, name, files):
        repo = self.dir / name
        repo.mkdir()
        for path, data in files.items():
            roll.write(repo, path, data)
        for args in (["init", "-q"], ["config", "uploadpack.allowFilter", "true"],
                     ["config", "uploadpack.allowAnySHA1InWant", "true"], ["add", "-A"],
                     ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "files"],
                     ["-c", "tag.gpgSign=false", "tag", "1.0.0.0"]):
            roll.git(*args, cwd=repo)
        return repo.as_uri(), roll.git("rev-parse", "HEAD", cwd=repo).strip()

    def test_only_the_wanted_files_come_with_the_pinned_dependency(self):
        v8, revision = self.remote("v8-remote", {"src/api.cc": b"v8", "src/other.cc": b"no"})
        pins = f"vars = {{\n  'v8_revision': '{revision}',\n}}\n".encode()
        chromium, _ = self.remote("chromium-remote", {"DEPS": pins, "ui/a.cc": text(), "ui/b.cc": b"no"})
        dest = self.dir / "dest"
        roll.stage_chromium(chromium, "1.0.0.0", ["ui/a.cc", "ui/missing.cc", "v8/src/api.cc"], dest,
                            {"v8": ("v8_revision", v8)})
        found = sorted(str(path.relative_to(dest)) for path in dest.rglob("*") if path.is_file())
        self.assertEqual(found, ["DEPS", "ui/a.cc", "v8/src/api.cc"])
        self.assertEqual(roll.read(dest, "ui/a.cc"), text())

    def test_an_unknown_version_is_a_problem(self):
        chromium, _ = self.remote("chromium-remote", {"DEPS": b""})
        with self.assertRaises(roll.series_base.Problem):
            roll.stage_chromium(chromium, "2.0.0.0", ["ui/a.cc"], self.dir / "dest", {})


class Arguments(unittest.TestCase):
    def test_the_version_must_look_like_chromium_s(self):
        argv, sys.argv = sys.argv, ["roll-check.py", "--to", "160"]
        try:
            with contextlib.redirect_stderr(io.StringIO()) as said, self.assertRaises(SystemExit) as stopped:
                roll.main()
        finally:
            sys.argv = argv
        self.assertEqual(stopped.exception.code, 2)
        self.assertIn("160 is not a Chromium version", said.getvalue())


if __name__ == "__main__":
    unittest.main()
