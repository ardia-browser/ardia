import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[1] / 'src/ardia/core/ac_extension_shortcuts.mm'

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
struct ActionInfo {
  enum class Type { kAction };
};
struct Command {
  std::string name;
  const std::string& command_name() const { return name; }
};
struct Extension {
  std::string id_;
  const std::string& id() const { return id_; }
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

namespace ui {
using CommandMap = std::map<std::string, extensions::Command>;
}

namespace extensions {
struct CommandService {
  enum QueryType { ACTIVE };
  enum CommandScope { REGULAR };
  static inline std::vector<content::BrowserContext*> get_calls;
  static inline std::vector<std::string> named_calls;
  static inline std::vector<std::string> action_calls;
  static CommandService* Get(content::BrowserContext* context) {
    assert(context != nullptr);
    get_calls.push_back(context);
    static CommandService service;
    return &service;
  }
  bool GetNamedCommands(const std::string& id,
                        QueryType,
                        CommandScope,
                        ui::CommandMap* commands) {
    named_calls.push_back(id);
    (*commands)["named_" + id] = Command{"named_" + id};
    return true;
  }
  bool GetExtensionActionCommand(const std::string& id,
                                 ActionInfo::Type,
                                 QueryType,
                                 Command* command,
                                 bool*) {
    action_calls.push_back(id);
    *command = Command{"_execute_action"};
    return true;
  }
};
}

namespace ardiacore {
class ExtensionShortcuts {
 public:
  explicit ExtensionShortcuts(content::BrowserContext* context)
      : context_(context) {}
  content::BrowserContext* browser_context() const { return context_; }
  bool PopulateCommands(const extensions::Extension* extension,
                        ui::CommandMap* commands);

 private:
  content::BrowserContext* context_;
};

@@POPULATE_COMMANDS@@
}

int main() {
  content::BrowserContext regular_ctx{false};
  content::BrowserContext otr_ctx{true};
  extensions::Extension regular_ext{"regular_only"};
  extensions::Extension incognito_ext{"incognito_ok"};
  extensions::util::incognito_allowed.insert("incognito_ok");

  ui::CommandMap commands;
  assert(!ardiacore::ExtensionShortcuts(nullptr).PopulateCommands(&regular_ext, &commands));
  assert(commands.empty());
  assert(extensions::CommandService::get_calls.empty());
  assert(extensions::CommandService::named_calls.empty());
  assert(extensions::CommandService::action_calls.empty());
  assert(extensions::util::calls.empty());

  assert(!ardiacore::ExtensionShortcuts(&regular_ctx).PopulateCommands(nullptr, &commands));
  assert(commands.empty());
  assert(extensions::CommandService::get_calls.empty());
  assert(extensions::CommandService::named_calls.empty());
  assert(extensions::CommandService::action_calls.empty());
  assert(extensions::util::calls.empty());

  assert(ardiacore::ExtensionShortcuts(&regular_ctx).PopulateCommands(&regular_ext, &commands));
  assert(commands.contains("named_regular_only"));
  assert(commands.contains("_execute_action"));
  assert(extensions::CommandService::get_calls.size() == 1);
  assert(extensions::CommandService::get_calls[0] == &regular_ctx);
  assert(extensions::CommandService::named_calls == std::vector<std::string>{"regular_only"});
  assert(extensions::CommandService::action_calls == std::vector<std::string>{"regular_only"});
  assert(extensions::util::calls.empty());

  commands.clear();
  assert(!ardiacore::ExtensionShortcuts(&otr_ctx).PopulateCommands(&regular_ext, &commands));
  assert(commands.empty());
  assert(extensions::CommandService::get_calls.size() == 1);
  assert(extensions::CommandService::named_calls.size() == 1);
  assert(extensions::CommandService::action_calls.size() == 1);
  assert(extensions::util::calls.size() == 1);
  assert(extensions::util::calls[0].first == "regular_only");
  assert(extensions::util::calls[0].second == &otr_ctx);

  assert(ardiacore::ExtensionShortcuts(&otr_ctx).PopulateCommands(&incognito_ext, &commands));
  assert(commands.contains("named_incognito_ok"));
  assert(commands.contains("_execute_action"));
  assert(extensions::CommandService::get_calls.size() == 2);
  assert(extensions::CommandService::get_calls[1] == &otr_ctx);
  assert(extensions::CommandService::named_calls.size() == 2);
  assert(extensions::CommandService::named_calls[1] == "incognito_ok");
  assert(extensions::CommandService::action_calls.size() == 2);
  assert(extensions::CommandService::action_calls[1] == "incognito_ok");
  assert(extensions::util::calls.size() == 2);
  assert(extensions::util::calls[1].first == "incognito_ok");
  assert(extensions::util::calls[1].second == &otr_ctx);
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


class ExtensionShortcutsTests(unittest.TestCase):
    @unittest.skipUnless(shutil.which(os.environ.get('CXX', 'c++')), 'no C++ compiler')
    def test_populate_commands_enforces_incognito_permission(self):
        source = SOURCE.read_text()
        method = extract_braced_function(source, 'bool ExtensionShortcuts::PopulateCommands(')
        self.assertIsNotNone(method, 'ExtensionShortcuts::PopulateCommands is missing')
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / 'extension-shortcuts-test'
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
                input=HARNESS.replace('@@POPULATE_COMMANDS@@', method),
                text=True,
                check=True,
            )
            subprocess.run([str(binary)], check=True)

    def test_source_includes_extension_util_and_browser_context_headers(self):
        source = SOURCE.read_text()
        self.assertIn('#include "extensions/browser/extension_util.h"', source)
        self.assertIn('#include "content/public/browser/browser_context.h"', source)


if __name__ == '__main__':
    unittest.main()
