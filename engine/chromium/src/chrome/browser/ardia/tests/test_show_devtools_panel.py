import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest


TESTS = pathlib.Path(__file__).resolve().parent
ARDIA_DIR = TESTS.parent
REPO = ARDIA_DIR.parents[5]
PAGE_COMMANDS = ARDIA_DIR / "ac_page_commands.cc"
DESKTOP_TAB_CALLS = REPO / "engine/ardiacore-desktop/src/ardia/desktop/ac_desktop_tab_calls.cc"


def extract_function(source, signature):
    start = source.index(signature)
    return source[start:source.index("\n}\n", start) + 3]


@unittest.skipUnless(shutil.which(os.environ.get("CXX", "c++")), "C++ compiler is required")
class ShowDevToolsPanelTests(unittest.TestCase):
    def test_named_panel_updates_pref_and_calls_devtools_api_show_panel(self):
        source = PAGE_COMMANDS.read_text()
        body = extract_function(source, "void ShowDevTools(content::WebContents* contents, std::string_view panel) {")
        harness = "\n".join([
            "#include <cassert>",
            "#include <cstdio>",
            "#include <map>",
            "#include <optional>",
            "#include <string>",
            "#include <string_view>",
            "#include <utility>",
            "#include <vector>",
            "constexpr int IDC_DEV_TOOLS_CONSOLE = 101;",
            "constexpr int IDC_DEV_TOOLS_INSPECT = 102;",
            "constexpr int IDC_DEV_TOOLS_TOGGLE = 103;",
            "namespace prefs { constexpr char kDevToolsPreferences[] = \"devtools.preferences\"; }",
            "namespace base {",
            "struct Value {",
            "  std::string text;",
            "  explicit Value(std::string s) : text(std::move(s)) {}",
            "};",
            "inline std::optional<std::string> WriteJson(const Value& v) {",
            "  return std::string(\"\\\"\") + v.text + \"\\\"\";",
            "}",
            "}",
            "struct PrefDict {",
            "  std::map<std::string, std::string> entries;",
            "  void Set(const std::string& key, std::string value) { entries[key] = std::move(value); }",
            "};",
            "struct PrefService {",
            "  std::map<std::string, PrefDict> dicts;",
            "};",
            "struct ScopedDictPrefUpdate {",
            "  PrefDict* dict;",
            "  ScopedDictPrefUpdate(PrefService* prefs, const char* name) : dict(&prefs->dicts[name]) {}",
            "  PrefDict* operator->() { return dict; }",
            "};",
            "struct Profile {",
            "  PrefService prefs;",
            "  PrefService* GetPrefs() { return &prefs; }",
            "  static Profile* FromBrowserContext(void* ctx) { return static_cast<Profile*>(ctx); }",
            "};",
            "namespace content {",
            "struct WebContents {",
            "  Profile* profile = nullptr;",
            "  void* GetBrowserContext() const { return profile; }",
            "};",
            "}",
            "struct DevToolsToggleAction {",
            "  static int Show() { return 1; }",
            "};",
            "enum class DevToolsOpenedByAction { kUnknown };",
            "struct DevToolsUIBindings {",
            "  std::vector<std::pair<std::string, std::string>> calls;",
            "  static DevToolsUIBindings* active;",
            "  static DevToolsUIBindings* ForWebContents(content::WebContents* wc) { return wc ? active : nullptr; }",
            "  void CallClientMethod(const char* api, const char* method, base::Value arg) {",
            "    calls.emplace_back(std::string(api) + \".\" + method, arg.text);",
            "  }",
            "};",
            "DevToolsUIBindings* DevToolsUIBindings::active = nullptr;",
            "struct DevToolsWindow {",
            "  content::WebContents* devtools_wc = nullptr;",
            "  static DevToolsWindow* active;",
            "  static std::vector<int> opens;",
            "  static DevToolsWindow* GetInstanceForInspectedWebContents(content::WebContents*) { return active; }",
            "  content::WebContents* GetDevToolsWebContents() { return devtools_wc; }",
            "  static void OpenDevToolsWindow(content::WebContents*, int action, DevToolsOpenedByAction) {",
            "    opens.push_back(action);",
            "  }",
            "};",
            "DevToolsWindow* DevToolsWindow::active = nullptr;",
            "std::vector<int> DevToolsWindow::opens;",
            "static std::vector<int> g_executed_commands;",
            "static bool g_execute_result = true;",
            "static bool ExecuteChromeCommand(content::WebContents*, int command_id) {",
            "  g_executed_commands.push_back(command_id);",
            "  return g_execute_result;",
            "}",
            body,
            "int main() {",
            "  Profile profile;",
            "  content::WebContents page{&profile};",
            "  content::WebContents devtools_wc{&profile};",
            "  DevToolsUIBindings bindings;",
            "  DevToolsWindow window{&devtools_wc};",
            "  ShowDevTools(&page, \"network\");",
            "  assert(g_executed_commands.empty());",
            "  assert(profile.prefs.dicts[prefs::kDevToolsPreferences].entries[\"panel-selected-tab\"] == \"\\\"network\\\"\");",
            "  assert(bindings.calls.empty());",
            "  assert(DevToolsWindow::opens.size() == 1);",
            "  DevToolsWindow::active = &window;",
            "  DevToolsUIBindings::active = &bindings;",
            "  ShowDevTools(&page, \"network\");",
            "  assert(bindings.calls.size() == 1);",
            "  assert(bindings.calls[0].first == \"DevToolsAPI.showPanel\");",
            "  assert(bindings.calls[0].second == \"network\");",
            "  assert(DevToolsWindow::opens.size() == 2);",
            "  ShowDevTools(&page, \"elements\");",
            "  assert(profile.prefs.dicts[prefs::kDevToolsPreferences].entries[\"panel-selected-tab\"] == \"\\\"elements\\\"\");",
            "  assert(bindings.calls.size() == 2 && bindings.calls[1].second == \"elements\");",
            "  ShowDevTools(&page, \"\");",
            "  assert(bindings.calls.size() == 2);",
            "  assert(DevToolsWindow::opens.size() == 4);",
            "  ShowDevTools(&page, \"console\");",
            "  ShowDevTools(&page, \"inspect\");",
            "  ShowDevTools(&page, \"toggle\");",
            "  assert((g_executed_commands == std::vector<int>{IDC_DEV_TOOLS_CONSOLE, IDC_DEV_TOOLS_INSPECT, IDC_DEV_TOOLS_TOGGLE}));",
            "  g_execute_result = false;",
            "  ShowDevTools(&page, \"toggle\");",
            "  ShowDevTools(&page, \"inspect\");",
            "  assert(profile.prefs.dicts[prefs::kDevToolsPreferences].entries[\"panel-selected-tab\"] == \"\\\"elements\\\"\");",
            "  assert(bindings.calls.size() == 2);",
            "  std::puts(\"ok\");",
            "  return 0;",
            "}",
            "",
        ])
        compiler = os.environ.get("CXX", "c++")
        with tempfile.TemporaryDirectory(prefix="ardia-show-devtools-panel-") as tmp:
            cc = pathlib.Path(tmp) / "show_devtools_panel.cc"
            binary = pathlib.Path(tmp) / "show_devtools_panel"
            cc.write_text(harness)
            built = subprocess.run(
                [compiler, "-std=c++20", "-Wall", "-Wextra", "-Werror", "-g",
                 "-fsanitize=address,undefined", "-fno-omit-frame-pointer",
                 str(cc), "-o", str(binary)],
                capture_output=True, text=True, timeout=120,
            )
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(binary)], capture_output=True, text=True, timeout=30)
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
            self.assertEqual(ran.stdout, "ok\n")

    def test_desktop_tab_calls_forwards_panel_and_page_commands_includes_headers(self):
        tab_calls = DESKTOP_TAB_CALLS.read_text()
        self.assertIn('ardia::ShowDevTools(contents, StringArg(args, "panel"));', tab_calls)
        page_commands = PAGE_COMMANDS.read_text()
        for header in (
            '#include "base/json/json_writer.h"',
            '#include "base/values.h"',
            '#include "chrome/browser/devtools/devtools_ui_bindings.h"',
            '#include "components/prefs/scoped_user_pref_update.h"',
        ):
            self.assertIn(header, page_commands)


if __name__ == "__main__":
    unittest.main()
