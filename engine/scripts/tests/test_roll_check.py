import contextlib
import importlib.util
import io
import os
import pathlib
import subprocess
import sys
import tempfile
import types
import unittest
import unittest.mock

ENGINE = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ENGINE))
sys.path.insert(0, str(ENGINE.parents[1] / "scripts/lib"))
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
        old = "/dev/null" if before is None else f"a/{path}"
        diff = subprocess.run(["git", "diff", "--no-index", "--no-prefix", old, f"b/{path}"], cwd=self.dir / "diff",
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

    def test_a_file_a_patch_creates_again_is_no_longer_gone(self):
        self.old.mkdir()
        self.new.mkdir()
        gone = {"ui/a.cc", "ui/b.cc"}
        create = self.step("create.patch", None, text())
        self.assertEqual(roll.carry(create, self.old, self.new, gone), (None, []))
        self.assertEqual(gone, {"ui/b.cc"})
        change = self.step("change.patch", text(), text(l20="ours\n"))
        self.assertEqual(roll.carry(change, self.old, self.new, gone), (None, []))
        self.assertEqual(roll.read(self.new, "ui/a.cc"), text(l20="ours\n"))

    def test_a_patch_that_fails_on_the_pinned_base_stops_the_run(self):
        self.trees(text(l20="other\n"), text())
        with self.assertRaisesRegex(roll.series_base.Problem, "p.patch doesn't apply to the pinned base"):
            roll.carry(self.step("p.patch", text(), text(l20="ours\n")), self.old, self.new, set())

    def test_a_layer_that_fails_on_the_pinned_base_stops_the_run(self):
        layer = types.SimpleNamespace(name="engine/chromium")
        for failing, outcome in (((), (None, [])), (("new",), ("conflict", ["rsync: no"]))):
            with unittest.mock.patch.object(roll.zero_fuzz, "apply_layer", lambda step, tree, env: ["rsync: no"] if tree in failing else []):
                self.assertEqual(roll.carry_layer(layer, "old", "new", {}), outcome)
        with unittest.mock.patch.object(roll.zero_fuzz, "apply_layer", lambda *args: ["rsync: no"]):
            with self.assertRaisesRegex(roll.series_base.Problem, "engine/chromium doesn't apply to the pinned base: rsync: no"):
                roll.carry_layer(layer, "old", "new", {})

    def test_a_core_hook_that_no_longer_fits_is_named_with_its_file(self):
        tools = self.dir / "tools"
        roll.write(tools, "rsync", b"#!/bin/sh\n")
        (tools / "rsync").chmod(0o755)
        layer = types.SimpleNamespace(name="engine/core")
        apply_layer = roll.zero_fuzz.apply_layer
        env = {"PATH": f"{tools}:{os.environ['PATH']}"}
        later = "; the hooks after it weren't tried"
        chrome = b'target(_dll_target_type, "chrome_dll") {\n'
        fits = chrome + b'      "//third_party/cld_3/src/src:cld_3",\n'
        for files, said in (
                ({"chrome/BUILD.gn": chrome},
                 "chrome/BUILD.gn: the hook for //chrome:chrome_dll no longer fits (ValueError: substring not found)" + later),
                ({"chrome/BUILD.gn": fits, "chrome/app/chrome_main.cc": b"int main;\n"},
                 "chrome/app/chrome_main.cc: the hook for ChromeMain's ACMainDelegate no longer fits (AssertionError)" + later)):
            tree = self.dir / said[:20].replace("/", "_")
            for path, data in files.items():
                roll.write(tree, path, data)
            with unittest.mock.patch.object(roll.zero_fuzz, "apply_layer",
                                            lambda step, at, env: [] if at == "old" else apply_layer(step, str(at), env)):
                self.assertEqual(roll.carry_layer(layer, "old", tree, env), ("conflict", [said]))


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

    def test_a_file_chromium_adds_where_a_patch_creates_one_is_a_conflict(self):
        before, after = self.dir / "before", self.dir / "after"
        before.mkdir()
        roll.write(after, "ui/new.cc", text(l5="chromium\n"))
        create = self.step("create.patch", None, text(), "ui/new.cc")
        paths = roll.created_paths([create])
        self.assertEqual(paths, {"ui/new.cc"})
        self.assertEqual(roll.move_base(self.new, before, after, paths), ({}, set()))
        self.old.mkdir()
        self.assertEqual(roll.carry(create, self.old, self.new, set()), ("conflict", ["ui/new.cc: 1 conflict"]))

    def test_a_file_helium_and_chromium_both_add_is_helium_s_to_port(self):
        before, after = self.dir / "before", self.dir / "after"
        roll.write(self.new, "both", b"helium")
        roll.write(after, "both", b"chromium")
        self.assertEqual(roll.move_base(self.new, before, after, ["both"]), ({"both": 1}, set()))

    def test_a_file_helium_removed_stays_removed(self):
        before, after = self.dir / "before", self.dir / "after"
        roll.write(before, "pruned", text())
        roll.write(after, "pruned", text(l5="chromium\n"))
        self.assertEqual(roll.move_base(self.new, before, after, ["pruned"]), ({}, set()))
        self.assertIsNone(roll.read(self.new, "pruned"))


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

    def test_a_dependency_pinned_inside_its_own_entry_is_found(self):
        webrtc, revision = self.remote("webrtc-remote", {"audio/send.cc": b"webrtc"})
        deps = f"deps = {{\n  'src/third_party/webrtc':\n    Var('webrtc_git') + '/src.git' + '@' + '{revision}',\n}}\n".encode()
        chromium, _ = self.remote("chromium-remote", {"DEPS": deps})
        dest = self.dir / "dest"
        roll.stage_chromium(chromium, "1.0.0.0", ["third_party/webrtc/audio/send.cc"], dest,
                            {"third_party/webrtc": ("src/third_party/webrtc", webrtc)})
        self.assertEqual(roll.read(dest, "third_party/webrtc/audio/send.cc"), b"webrtc")

    def test_a_path_in_a_checkout_it_cannot_fetch_is_a_problem(self):
        deps = b"deps = {\n  'src/third_party/skia': {\n    'url': 'x',\n  },\n}\n"
        chromium, _ = self.remote("chromium-remote", {"DEPS": deps})
        with self.assertRaisesRegex(roll.series_base.Problem, "third_party/skia/src/a.cc is in Chromium's separate third_party/skia checkout"):
            roll.stage_chromium(chromium, "1.0.0.0", ["third_party/skia/src/a.cc"], self.dir / "dest", {})

    def test_a_version_without_a_deps_file_is_a_problem(self):
        chromium, _ = self.remote("chromium-remote", {"ui/a.cc": text()})
        with self.assertRaisesRegex(roll.series_base.Problem, "Chromium 1.0.0.0 has no DEPS file"):
            roll.stage_chromium(chromium, "1.0.0.0", ["ui/a.cc"], self.dir / "dest", {})

    def test_an_unknown_version_is_a_problem(self):
        chromium, _ = self.remote("chromium-remote", {"DEPS": b""})
        with self.assertRaises(roll.series_base.Problem):
            roll.stage_chromium(chromium, "2.0.0.0", ["ui/a.cc"], self.dir / "dest", {})


class Arguments(unittest.TestCase):
    def run_with_a_bad_version(self):
        with unittest.mock.patch.object(sys, "argv", ["roll-check.py", "--to", "160"]), \
                contextlib.redirect_stderr(io.StringIO()) as said, self.assertRaises(SystemExit) as stopped:
            roll.main()
        self.assertEqual(stopped.exception.code, 2)
        return said.getvalue()

    def test_the_version_must_look_like_chromium_s(self):
        self.assertIn("160 is not a Chromium version", self.run_with_a_bad_version())

    def test_a_caller_s_repository_is_never_the_one_it_works_in(self):
        inherited = dict.fromkeys(("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_COMMON_DIR"), "/nowhere")
        with unittest.mock.patch.dict(os.environ, inherited):
            self.run_with_a_bad_version()
            self.assertEqual([name for name in inherited if name in os.environ], [])


if __name__ == "__main__":
    unittest.main()
