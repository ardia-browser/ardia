import unittest

from prepare import PATCHES, SHARED, shared_patches


class AndroidPatchesTest(unittest.TestCase):
    def test_shared_patches_exist_and_keep_desktop_order(self):
        patches = shared_patches((PATCHES / "series").read_text())
        for patch in patches:
            self.assertTrue(patch.is_file(), patch)
        names = sorted(SHARED, reverse=True)
        series = "\n".join(f"chromium {name}" for name in names)
        self.assertEqual([patch.name for patch in shared_patches(series)], names)

    def test_missing_repeated_and_restricted_patches_fail(self):
        series = (PATCHES / "series").read_text()
        entry = "chromium " + sorted(SHARED)[0]
        for replacement in ("", f"{entry}\n{entry}", f"{entry} linux"):
            with self.subTest(replacement=replacement), self.assertRaises(SystemExit):
                shared_patches(series.replace(entry, replacement))
