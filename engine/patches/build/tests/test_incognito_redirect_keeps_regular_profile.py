from pathlib import Path
import subprocess
import tempfile
import unittest


PATCH = Path(__file__).resolve().parents[2] / "chromium-incognito-redirect-keeps-regular-profile.patch"

HARNESS = r"""
#include <cstdio>
#include <initializer_list>

struct Profile { Profile* original; };
struct Browser { Profile* profile; bool tab_strip; int tabs; };
struct NavigateParams {
  enum class WindowAction { kNoAction, kShowWindow };
  Browser* browser;
  Profile* initiating_profile;
  WindowAction window_action = WindowAction::kNoAction;
  bool user_gesture = true;
  bool should_trigger_session_restore = false;
};

Profile regular{&regular};
Profile incognito{&regular};
Browser regular_window{&regular, false, 1};
Browser incognito_window{&incognito, false, 1};

Browser* GetOrCreateBrowser(Profile* profile, bool, bool) {
  return profile == &regular ? &regular_window : &incognito_window;
}

void Redirect(NavigateParams* params) {
  Profile* profile = params->initiating_profile->original;
  {
@REDIRECT@
}

Browser* Target(const NavigateParams& params) {
  if (params.browser && (params.browser->tab_strip || params.browser->tabs == 0)) return params.browser;
  return GetOrCreateBrowser(params.initiating_profile, params.user_gesture, false);
}

int main() {
  int wrong = 0;
  for (bool tab_strip : {false, true})
    for (int tabs : {0, 1, 2})
      for (Profile* from : {&regular, &incognito}) {
        regular_window.tab_strip = tab_strip;
        regular_window.tabs = tabs;
        NavigateParams params{&incognito_window, from};
        Redirect(&params);
        wrong += Target(params)->profile != &regular;
      }
  std::printf("%d wrong\n", wrong);
  return wrong != 0;
}
"""


class IncognitoRedirectTest(unittest.TestCase):
    def outcome(self, kept):
        lines = PATCH.read_text().split("@@\n", 1)[1].splitlines()
        block = [line[1:] for line in lines if line.startswith(kept)]
        source = HARNESS.replace("@REDIRECT@", "\n".join(block[:block.index("  }") + 1]))
        with tempfile.TemporaryDirectory() as folder:
            file, binary = Path(folder) / "redirect.cc", Path(folder) / "redirect"
            file.write_text(source)
            subprocess.run(["c++", "-std=c++20", str(file), "-o", str(binary)], check=True)
            return subprocess.run([str(binary)], capture_output=True, text=True)

    def test_a_page_kept_out_of_incognito_never_opens_there(self):
        result = self.outcome((" ", "+"))
        self.assertEqual(result.returncode, 0, result.stdout)

    def test_a_hosted_window_without_a_tab_strip_sent_it_back_before(self):
        self.assertEqual(self.outcome(" ").stdout, "2 wrong\n")


if __name__ == "__main__":
    unittest.main()
