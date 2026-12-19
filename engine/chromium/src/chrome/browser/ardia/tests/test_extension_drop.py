import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest


TESTS = pathlib.Path(__file__).resolve().parent
REPO = TESTS.parents[6]
EXTENSION_DROP = REPO / "engine/ardiacore/src/ardia/core/ac_extension_drop.mm"


def extract_function(source, signature):
    start = source.index(signature)
    return source[start:source.index("\n}\n", start) + 3]


@unittest.skipUnless(shutil.which(os.environ.get("CXX", "c++")), "C++ compiler is required")
class ExtensionDropTests(unittest.TestCase):
    def test_private_policy_blocked_and_oversized_crx_drops_report_failure(self):
        source = EXTENSION_DROP.read_text()
        install = extract_function(source, "bool InstallDroppedExtensions(")
        validate = ""
        if "bool ValidateDroppedFiles(" in source:
            validate = extract_function(source, "bool ValidateDroppedFiles(")
        harness = "\n".join([
            "#include <cassert>",
            "#include <cstddef>",
            "#include <cstdio>",
            "#include <string>",
            "#include <vector>",
            "namespace base {",
            "struct FilePath {",
            "  std::string path;",
            "  const std::string& value() const { return path; }",
            "};",
            "}",
            "namespace content {",
            "struct DropData {",
            "  std::vector<base::FilePath> files;",
            "};",
            "struct WebContents {",
            "  void* ctx = nullptr;",
            "  void* GetBrowserContext() const { return ctx; }",
            "};",
            "}",
            "struct Profile {",
            "  bool otr = false;",
            "  bool blocklisted = false;",
            "  bool IsOffTheRecord() const { return otr; }",
            "  static Profile* FromBrowserContext(void* ctx) { return static_cast<Profile*>(ctx); }",
            "};",
            "namespace extensions {",
            "struct ExtensionManagement {",
            "  bool blocklisted = false;",
            "  bool BlocklistedByDefault() const { return blocklisted; }",
            "};",
            "struct ExtensionManagementFactory {",
            "  static ExtensionManagement* GetForBrowserContext(Profile* p) {",
            "    static ExtensionManagement m;",
            "    m.blocklisted = p->blocklisted;",
            "    return &m;",
            "  }",
            "};",
            "}",
            "static std::vector<base::FilePath> ExtensionFiles(const content::DropData& drop) { return drop.files; }",
            "static std::vector<std::u16string> g_failures;",
            "static int g_host_installs = 0;",
            "static int g_engine_installs = 0;",
            "static void HostExtensionInstallFailed(content::WebContents*, const std::u16string& message) {",
            "  g_failures.push_back(message);",
            "}",
            validate,
            "static bool HostInstallsDroppedFiles(content::WebContents* contents, const std::vector<base::FilePath>& files) {",
            "  (void)contents;",
            "  (void)files;",
            "  ++g_host_installs;",
            "  return true;",
            "}",
            "static void InstallInEngine(content::WebContents*, Profile*, const std::vector<base::FilePath>&) {",
            "  ++g_engine_installs;",
            "}",
            install,
            "int main() {",
            "  content::DropData one{{base::FilePath{\"/tmp/ext.crx\"}}};",
            "  Profile priv{true, false};",
            "  content::WebContents priv_wc{&priv};",
            "  assert(InstallDroppedExtensions(&priv_wc, one));",
            "  assert(g_failures.size() == 1 && !g_failures[0].empty());",
            "  assert(g_host_installs == 0 && g_engine_installs == 0);",
            "  g_failures.clear();",
            "  Profile blocked{false, true};",
            "  content::WebContents blocked_wc{&blocked};",
            "  assert(InstallDroppedExtensions(&blocked_wc, one));",
            "  assert(g_failures.size() == 1 && !g_failures[0].empty());",
            "  assert(g_host_installs == 0 && g_engine_installs == 0);",
            "  g_failures.clear();",
            "  Profile normal{false, false};",
            "  content::WebContents normal_wc{&normal};",
            "  assert(!InstallDroppedExtensions(&normal_wc, content::DropData{}));",
            "  assert(g_failures.empty());",
            "  assert(InstallDroppedExtensions(&normal_wc, one));",
            "  assert(g_failures.empty() && g_host_installs == 1);",
            "  std::puts(\"ok\");",
            "  return 0;",
            "}",
            "",
        ])
        compiler = os.environ.get("CXX", "c++")
        with tempfile.TemporaryDirectory(prefix="ardia-extension-drop-") as tmp:
            cc = pathlib.Path(tmp) / "extension_drop.cc"
            binary = pathlib.Path(tmp) / "extension_drop"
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

    def test_host_limit_validation_reports_failure_for_too_many_or_too_long_paths(self):
        source = EXTENSION_DROP.read_text()
        validate = extract_function(source, "bool ValidateDroppedFiles(")
        host_fn = extract_function(source, "bool HostInstallsDroppedFiles(")
        self.assertIn("if (!ValidateDroppedFiles(files, &reason)) {", host_fn)
        self.assertIn("HostExtensionInstallFailed(contents, reason);", host_fn)
        self.assertIn("if (!path) {\n      HostExtensionInstallFailed(", host_fn)
        harness = "\n".join([
            "#include <cassert>",
            "#include <cstddef>",
            "#include <cstdio>",
            "#include <string>",
            "#include <vector>",
            "namespace base {",
            "struct FilePath {",
            "  std::string path;",
            "  const std::string& value() const { return path; }",
            "};",
            "}",
            validate,
            "int main() {",
            "  std::u16string reason;",
            "  std::vector<base::FilePath> ok(16, base::FilePath{\"/tmp/a.crx\"});",
            "  assert(ValidateDroppedFiles(ok, &reason));",
            "  assert(reason.empty());",
            "  std::vector<base::FilePath> too_many(17, base::FilePath{\"/tmp/a.crx\"});",
            "  assert(!ValidateDroppedFiles(too_many, &reason));",
            "  assert(!reason.empty());",
            "  reason.clear();",
            "  std::vector<base::FilePath> too_long{base::FilePath{std::string(128 * 1024 + 1, 'a')}};",
            "  assert(!ValidateDroppedFiles(too_long, &reason));",
            "  assert(!reason.empty());",
            "  std::puts(\"ok\");",
            "  return 0;",
            "}",
            "",
        ])
        compiler = os.environ.get("CXX", "c++")
        with tempfile.TemporaryDirectory(prefix="ardia-extension-drop-limits-") as tmp:
            cc = pathlib.Path(tmp) / "limits.cc"
            binary = pathlib.Path(tmp) / "limits"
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


if __name__ == "__main__":
    unittest.main()
