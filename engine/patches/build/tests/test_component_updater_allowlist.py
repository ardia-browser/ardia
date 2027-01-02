#!/usr/bin/env python3
import re
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[4]
PATCHES = REPO / 'engine/patches'
SHARED = 'chromium-component-updater-security-only.patch'
LINUX = 'chromium-linux-widevine-component.patch'
ENGINE_DOC = REPO / 'spec/engine/build.md'

ALLOWED = re.compile(r'^\+ {8}"([a-p]{32})",$', re.M)
NAMED = re.compile(r'^\+  const std::string (\w+) = "([a-p]{32})";$', re.M)
EXPECTED = re.compile(r'^\+  EXPECT_EQ\((\w+), crxs\[\d+\]->app_id\);$', re.M)

COMPONENTS = {
    SHARED: {
        'efniojlnjndmcbiieegkicadnoecjjef': 'pki_metadata',
        'giekcmmlnklenlaomppkphknjmnnpneh': 'ssl_error_assistant',
        'hfnkpimlhhgieaddgfemjhofmfblmnib': 'crl_set',
        'jflookgnkcckhobaglndicnbbgbonegd': 'safety_tips',
    },
    LINUX: {'oimompecagnajdejgnnjijobebaeigek': 'widevine_cdm'},
}


class ComponentUpdaterAllowlist(unittest.TestCase):
    def test_only_the_reviewed_components_are_fetched(self):
        for name, components in COMPONENTS.items():
            with self.subTest(name):
                self.assertEqual(ALLOWED.findall((PATCHES / name).read_text()), list(components))

    def test_each_component_is_expected_by_the_unit_test(self):
        for name, components in COMPONENTS.items():
            with self.subTest(name):
                patch = (PATCHES / name).read_text()
                ids = {variable: component for variable, component in NAMED.findall(patch)}
                self.assertEqual({ids[variable]: variable for variable in EXPECTED.findall(patch)}, components)

    def test_each_component_is_in_the_engine_doc(self):
        rows = {line.split('`')[1]: line for line in ENGINE_DOC.read_text().splitlines() if line.startswith('| `')}
        for component in COMPONENTS[SHARED]:
            self.assertIn(f'`{component}`', rows[SHARED])


if __name__ == '__main__':
    unittest.main()
