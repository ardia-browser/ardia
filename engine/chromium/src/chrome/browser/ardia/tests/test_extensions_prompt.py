import pathlib
import shutil
import tempfile
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class ExtensionPromptTests(unittest.TestCase):
    def test_turning_an_extension_on_asks_with_and_without_a_page(self):
        source = (TESTS.parent / "ac_extensions.cc").read_text()
        kept = source.index("  void Release() override {")
        asked = source.index("  void CheckPermissionsIncrease(")
        with tempfile.TemporaryDirectory(prefix="ardia-extensions-prompt-") as directory:
            include = pathlib.Path(directory) / "prompt.inc"
            include.write_text(
                source[kept:source.index("  void Listed(int key,", kept)]
                + source[asked:source.index("  base::WeakPtrFactory<ExtensionsState>", asked)]
            )
            build_and_run(
                self, [TESTS / "extension_prompt/scenarios.cc"], [directory],
                "extension prompts passed", directory,
            )


if __name__ == "__main__":
    unittest.main()
