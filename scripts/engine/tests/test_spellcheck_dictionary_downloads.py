import hashlib
import importlib.util
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

ENGINE = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ENGINE))
import series_base  # noqa: E402

spec = importlib.util.spec_from_file_location("series_zero_fuzz", ENGINE / "series-zero-fuzz.py")
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)

HARNESS = pathlib.Path(__file__).resolve().parent / "spellcheck_dictionary"
HELPER = "components/helium_services/helium_services_helpers.cc"
SPELLCHECK_PATCH = "chromium-spellcheck-dictionary-downloads.patch"
FUNCTIONS = (
    "GURL GetDummyURL(",
    "bool ShouldAccessServices(",
    "bool ShouldAccessDictionaryService(",
    "GURL GetSpellcheckURL(",
)
WARNINGS = ["-Wall", "-Wextra", "-Werror", "-Wno-unused-function", "-Wno-unused-parameter"]
SANITIZERS = ["-g", "-O2", "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-fno-omit-frame-pointer"]


def compiler():
    return shutil.which("clang++") or shutil.which("g++")


def extract_functions(source):
    functions, found, body = [], set(), None
    for line in source.splitlines():
        if body is None:
            signature = next((name for name in FUNCTIONS if line.startswith(name)), None)
            if signature:
                found.add(signature)
                body = [line]
            continue
        body.append(line)
        if line == "}":
            functions.append("\n".join(body))
            body = None
    missing = [name for name in FUNCTIONS if name not in found]
    if missing or body is not None:
        raise AssertionError(f"{HELPER}: can't find whole functions {missing or [body[0]]}")
    return "\n\n".join(functions) + "\n"


def read_member(tarball, path):
    manifest = series_base.read_manifest(tarball)
    want = manifest["files"].get(path)
    if want is None:
        raise AssertionError(f"{tarball} doesn't hold {path}: {checker.REPACK}")
    with series_base.open_archive(tarball) as tar:
        for member in series_base.members(tar, tarball):
            if member.name == series_base.FILES_ROOT + path and member.isfile():
                data = tar.extractfile(member).read(member.size)
                if hashlib.sha256(data).hexdigest() != want.get("sha256"):
                    raise AssertionError(f"{tarball}: {path} doesn't match its manifest's sha256")
                return data
    raise AssertionError(f"{tarball}: its manifest lists {path}, but it doesn't hold it")


def patch_for_file(patch_path, rel_path, scratch, index):
    text = pathlib.Path(patch_path).read_text(encoding="utf-8", errors="surrogateescape")
    parts = [
        "".join(entry["header"] + [line for hunk in entry["hunks"] for line in hunk])
        for entry in series_base.split_hunks(text)
        if entry["path"] == rel_path
    ]
    out = scratch / f"step-{index}.patch"
    out.write_text("".join(parts), encoding="utf-8", errors="surrogateescape")
    return out


def helper_versions(platform, scratch):
    ident = series_base.identity(platform)
    row = series_base.find_row(ident)
    if row is None:
        raise AssertionError(checker.stale_message(ident))
    tarball = checker.fetch(row, series_base.default_cache(), checker.DEFAULT_REPO)
    tree = scratch / platform
    (tree / HELPER).parent.mkdir(parents=True)
    (tree / HELPER).write_bytes(read_member(tarball, HELPER))
    steps = series_base.load_series().read_series(platform)
    touching = [step for step in steps if HELPER in (path for path, _ in step.paths())]
    before = None
    for index, step in enumerate(touching):
        if step.kind != "chromium":
            raise AssertionError(f"{step.name} writes {HELPER} as a layer; this test reads only patches")
        if step.name == SPELLCHECK_PATCH:
            before = (tree / HELPER).read_text()
        scoped = patch_for_file(step.patch, HELPER, scratch, index)
        problems, offsets = checker.apply_strict(str(scoped), str(tree))
        if problems or (step.name == SPELLCHECK_PATCH and offsets):
            raise AssertionError(f"{step.name} doesn't apply cleanly to {platform}'s base: {problems or offsets}")
    return before, (tree / HELPER).read_text(), [step.name for step in touching]


def build_and_run(test, before, after, directory):
    generated = directory / "generated"
    generated.mkdir()
    (generated / "before.inc").write_text(extract_functions(before))
    (generated / "after.inc").write_text(extract_functions(after))
    executable = directory / "spellcheck_dictionary"
    compiled = subprocess.run(
        [compiler(), "-std=c++20", *WARNINGS, *SANITIZERS, "-I", str(HARNESS), "-I", str(generated),
         str(HARNESS / "harness.cc"), "-o", str(executable)],
        capture_output=True, text=True, timeout=300)
    test.assertEqual(compiled.returncode, 0, compiled.stderr)
    result = subprocess.run([str(executable)], capture_output=True, text=True, timeout=300)
    test.assertEqual(result.returncode, 0, result.stdout + result.stderr)
    test.assertIn("spellcheck dictionary: ", result.stdout)
    return result.stdout


class SpellcheckDictionaryDownloadTests(unittest.TestCase):
    def test_patch_applies_only_to_linux_and_windows(self):
        series = series_base.load_series()
        linux_steps = [step.name for step in series.read_series("linux")]
        win_steps = [step.name for step in series.read_series("win")]
        mac_steps = [step.name for step in series.read_series("mac")]
        self.assertIn(SPELLCHECK_PATCH, linux_steps)
        self.assertIn(SPELLCHECK_PATCH, win_steps)
        self.assertNotIn(SPELLCHECK_PATCH, mac_steps)

    def test_spellcheck_url_resolves_only_when_enabled_and_fails_on_revert(self):
        if compiler() is None:
            self.fail("clang++ or g++ is required to build the spellcheck dictionary harness")
        with tempfile.TemporaryDirectory(prefix="ardia-spellcheck-dict-") as scratch:
            scratch = pathlib.Path(scratch)
            before, after, touching = helper_versions("linux", scratch)
            self.assertIn(SPELLCHECK_PATCH, touching)
            self.assertIsNotNone(before)
            self.assertNotEqual(before, after)
            build_dir = scratch / "build"
            build_dir.mkdir()
            build_and_run(self, before, after, build_dir)


if __name__ == "__main__":
    unittest.main()
