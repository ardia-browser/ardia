import pathlib
import shutil
import tempfile
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent


def extract_function(source, signature):
    start = source.index(signature)
    opened = source.index("{", start)
    depth = 0
    for index in range(opened, len(source)):
        depth += {"{": 1, "}": -1}.get(source[index], 0)
        if depth == 0:
            return source[start : index + 1]
    raise AssertionError(f"{signature} never closes")


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class ExtensionEnableTests(unittest.TestCase):
    def test_turning_on_a_stopped_extension_starts_it_again(self):
        source = (TESTS.parent / "ac_extensions.cc").read_text()
        helpers = "\n\n".join([
            extract_function(source, "const Extension* Find("),
            extract_function(source, "const extensions::ManagementAPIDelegate* ManagementDelegate("),
            extract_function(source, "bool UserMayModify("),
        ])
        set_enabled = extract_function(source, "AC_PROFILE_CALL(ac_extensions_set_enabled)")
        with tempfile.TemporaryDirectory(prefix="ardia-extensions-enable-") as directory:
            (pathlib.Path(directory) / "helpers.inc").write_text(helpers + "\n")
            (pathlib.Path(directory) / "set_enabled.inc").write_text(set_enabled + "\n")
            build_and_run(
                self, [TESTS / "extension_enable/scenarios.cc"], [directory],
                "extension enable scenarios passed", directory,
            )


if __name__ == "__main__":
    unittest.main()
