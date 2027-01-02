import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[1] / 'src/ardia/core/ardiacore_tab_extensions.mm'

HARNESS = r'''
#include <cassert>
#include <map>
#include <set>
#include <string>
#include <utility>
#include <vector>

namespace content {
struct BrowserContext {
  bool off_the_record = false;
  bool IsOffTheRecord() const { return off_the_record; }
};
}

namespace extensions {
struct Extension {
  std::string id;
};

struct ExtensionSet {
  std::map<std::string, const Extension*> by_id;
  const Extension* GetByID(const std::string& id) const {
    auto it = by_id.find(id);
    return it == by_id.end() ? nullptr : it->second;
  }
};

struct ExtensionRegistry {
  ExtensionSet enabled;
  static inline std::map<content::BrowserContext*, ExtensionRegistry*> registries;
  static ExtensionRegistry* Get(content::BrowserContext* context) {
    auto it = registries.find(context);
    return it == registries.end() ? nullptr : it->second;
  }
  const ExtensionSet& enabled_extensions() const { return enabled; }
};

namespace util {
inline std::set<std::string> incognito_allowed;
inline std::vector<std::pair<std::string, content::BrowserContext*>> calls;
inline bool IsIncognitoEnabled(const std::string& id,
                               content::BrowserContext* context) {
  calls.emplace_back(id, context);
  return incognito_allowed.contains(id);
}
}
}

@@ENABLED_EXTENSION@@

int main() {
  content::BrowserContext regular_context{false};
  content::BrowserContext otr_context{true};
  content::BrowserContext no_registry_context{false};

  extensions::Extension ext_regular{"regular_only"};
  extensions::Extension ext_incognito{"incognito_ok"};
  extensions::ExtensionRegistry registry;
  registry.enabled.by_id[ext_regular.id] = &ext_regular;
  registry.enabled.by_id[ext_incognito.id] = &ext_incognito;

  extensions::ExtensionRegistry::registries[&regular_context] = &registry;
  extensions::ExtensionRegistry::registries[&otr_context] = &registry;
  extensions::util::incognito_allowed.insert("incognito_ok");
  extensions::util::incognito_allowed.insert("missing_ext");

  assert(EnabledExtension(nullptr, "regular_only") == nullptr);
  assert(EnabledExtension(&no_registry_context, "regular_only") == nullptr);
  assert(EnabledExtension(&regular_context, "missing_ext") == nullptr);
  assert(EnabledExtension(&otr_context, "missing_ext") == nullptr);

  assert(EnabledExtension(&regular_context, "regular_only") == &ext_regular);
  assert(EnabledExtension(&regular_context, "incognito_ok") == &ext_incognito);
  assert(extensions::util::calls.empty());

  assert(EnabledExtension(&otr_context, "regular_only") == nullptr);
  assert(extensions::util::calls.size() == 1);
  assert(extensions::util::calls[0].first == "regular_only");
  assert(extensions::util::calls[0].second == &otr_context);

  assert(EnabledExtension(&otr_context, "incognito_ok") == &ext_incognito);
  assert(extensions::util::calls.size() == 2);
  assert(extensions::util::calls[1].first == "incognito_ok");
  assert(extensions::util::calls[1].second == &otr_context);
  return 0;
}
'''


def extract_braced_function(source, signature):
    start = source.find(signature)
    if start < 0:
        return None
    open_brace = source.find('{', start + len(signature) - 1)
    if open_brace < 0:
        return None
    depth = 0
    for index in range(open_brace, len(source)):
        char = source[index]
        if char == '{':
            depth += 1
        elif char == '}':
            depth -= 1
            if depth == 0:
                return source[start:index + 1]
    return None


class TabExtensionsTests(unittest.TestCase):
    @unittest.skipUnless(shutil.which(os.environ.get('CXX', 'c++')), 'no C++ compiler')
    def test_enabled_extension_enforces_incognito_permission(self):
        source = SOURCE.read_text()
        helper = extract_braced_function(
            source, 'const extensions::Extension* EnabledExtension('
        )
        self.assertIsNotNone(helper, 'EnabledExtension helper is missing')
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / 'tab-extensions-test'
            subprocess.run(
                [
                    os.environ.get('CXX', 'c++'),
                    '-std=c++20',
                    '-Wall',
                    '-Wextra',
                    '-Werror',
                    '-UNDEBUG',
                    '-x',
                    'c++',
                    '-',
                    '-o',
                    str(binary),
                ],
                input=HARNESS.replace('@@ENABLED_EXTENSION@@', helper),
                text=True,
                check=True,
            )
            subprocess.run([str(binary)], check=True)

    def test_all_tab_extension_methods_use_enabled_extension(self):
        source = SOURCE.read_text()
        self.assertIn('#include "extensions/browser/extension_util.h"', source)
        self.assertIn('#include "content/public/browser/browser_context.h"', source)
        methods = [
            '- (NSString*)executeExtensionAction:',
            '- (NSDictionary<NSString*, NSDictionary*>*)actionStatesForExtensions:',
            '- (NSString*)sidePanelURLForExtension:',
        ]
        for signature in methods:
            with self.subTest(method=signature):
                body = extract_braced_function(source, signature)
                self.assertIsNotNone(body, f'{signature} is missing')
                self.assertIn('EnabledExtension(', body)
                self.assertNotIn('enabled_extensions().GetByID(', body)


if __name__ == '__main__':
    unittest.main()
