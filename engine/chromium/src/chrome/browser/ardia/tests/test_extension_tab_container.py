import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


PATCHES = Path(__file__).resolve().parents[6] / "patches"


def patched(name):
    return "\n".join(
        line[1:] for line in (PATCHES / name).read_text().splitlines()
        if line.startswith((" ", "+")) and not line.startswith("+++")
    )


def between(text, start, end):
    begin = text.index(start)
    return text[begin:text.index(end, begin)]


@unittest.skipUnless(shutil.which(os.environ.get("CXX", "c++")), "no C++ compiler")
class ExtensionTabContainer(unittest.TestCase):
    def test_an_extension_tab_loads_in_the_container_of_the_opener_the_strip_reports(self):
        opener = patched("chromium-extension-tab-opener.patch")
        containers = patched("chromium-ardia-container-partitions.patch")
        parts = {
            "CREATE_TAB": between(opener, "  if (opener_tab) {", "  base::expected<content::WebContents*"),
            "TRANSFER_OPENER": between(opener, "  navigate_params.tabstrip_opener =", "  navigate_params.user_gesture"),
            "PICK_PARTITION": between(opener, "  content::SiteInstance* partition_source =", "  if (source_partition &&"),
            "USE_PARTITION": between(containers, "  if (source_partition &&", "\n\n  WebContents::CreateParams"),
            "INSERT_TAB": between(opener, "      TabStripModel* strip =", "      strip->AddTab("),
        }
        source = HARNESS
        for name, code in parts.items():
            source = source.replace(f"@@{name}@@", code)
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "extension_tab_container"
            subprocess.run([os.environ.get("CXX", "c++"), "-std=c++20", "-x", "c++", "-", "-o", binary],
                           input=source, text=True, check=True, timeout=120)
            ran = subprocess.run([binary], capture_output=True, text=True, timeout=60)
            self.assertEqual(ran.returncode, 0, ran.stdout)


HARNESS = r"""
#include <cstdio>
#include <string>
#include <string_view>
#include <vector>

struct Profile;
namespace base {
bool StartsWith(std::string_view text, std::string_view prefix) { return text.starts_with(prefix); }
}
namespace extensions {
constexpr char kExtensionScheme[] = "chrome-extension";
}
namespace extension_misc {
constexpr int kPdfExtensionId = 1;
}
struct GURL {
  std::string scheme;
  bool SchemeIs(std::string_view wanted) const { return scheme == wanted; }
};
namespace content {
struct StoragePartitionConfig {
  std::string domain;
  const std::string& partition_domain() const { return domain; }
};
struct StoragePartition {
  StoragePartitionConfig config;
  const StoragePartitionConfig& GetConfig() const { return config; }
};
struct SiteInstance {
  Profile* profile;
  StoragePartition partition;
  Profile* GetBrowserContext() { return profile; }
  SiteInstance* get() { return this; }
};
struct WebContents {
  SiteInstance* site = nullptr;
  WebContents* outer = nullptr;
  WebContents* GetOutermostWebContents() { return outer ? outer : this; }
  WebContents* GetWeakPtr() { return this; }
  SiteInstance* GetSiteInstance() { return site; }
};
}
using content::WebContents;
struct Profile {
  content::StoragePartition* GetStoragePartition(content::SiteInstance* site, bool) {
    return &site->partition;
  }
};
namespace tab_util {
std::string GetSiteInstanceForNewTab(Profile*, const GURL&, const content::StoragePartitionConfig& config) {
  return config.domain;
}
}
template <typename T>
struct Pointer {
  T* value = nullptr;
  Pointer& operator=(T* p) { value = p; return *this; }
  T* get() const { return value; }
  T* operator->() const { return value; }
  explicit operator bool() const { return value; }
};
struct TabStripModel {
  static constexpr int kNoTab = -1;
  std::vector<WebContents*> tabs;
  int GetIndexOfWebContents(WebContents* tab) {
    for (size_t i = 0; i < tabs.size(); ++i) {
      if (tabs[i] == tab) return static_cast<int>(i);
    }
    return kNoTab;
  }
  WebContents* GetTabAtIndex(int index) { return tabs[index]; }
};
struct Browser {
  Profile* profile;
  TabStripModel strip;
  Profile* GetProfile() { return profile; }
  TabStripModel* GetTabStripModel() { return &strip; }
};
struct Extension {
  int identifier;
  int id() const { return identifier; }
};
struct Params {
  Browser* browser = nullptr;
  Pointer<WebContents> opener;
  Pointer<WebContents> tabstrip_opener;
  Pointer<content::SiteInstance> source_site_instance;
};
struct Tab {
  WebContents* opener = nullptr;
  void set_opener(WebContents* tab) { opener = tab; }
};
struct Opened {
  std::string listed;
  std::string loaded;
};

Opened Open(Browser* browser, Extension* caller, WebContents* sender, WebContents* opener_tab,
            content::SiteInstance* source, const GURL& url) {
  auto extension = [&] { return caller; };
  auto GetSenderWebContents = [&] { return sender; };
  Params options;
@@CREATE_TAB@@
  Params navigate_params;
  navigate_params.browser = browser;
  navigate_params.source_site_instance = source;
  {
    const auto& params = options;
@@TRANSFER_OPENER@@
  }
  Opened opened;
  {
    const Params& params = navigate_params;
    std::string initial_site_instance_for_new_contents;
@@PICK_PARTITION@@
@@USE_PARTITION@@
    opened.loaded = initial_site_instance_for_new_contents;
  }
  auto* params = &navigate_params;
  Tab tab;
  auto* tab_to_insert = &tab;
@@INSERT_TAB@@
  const std::string domain = tab.opener ? tab.opener->site->partition.config.domain : "";
  opened.listed = domain.starts_with("ardia-container-") ? domain : "";
  return opened;
}

int main() {
  Profile profile, other_profile;
  const std::string work = "ardia-container-work", home = "ardia-container-home";
  content::SiteInstance sites[] = {{&profile, {{""}}}, {&profile, {{work}}}, {&profile, {{home}}},
                                   {&profile, {{"an-isolated-app"}}}};
  content::SiteInstance foreign_site{&other_profile, {{work}}};
  Extension viewer{extension_misc::kPdfExtensionId}, other{2};
  int failures = 0;
  auto expect = [&](bool ok, const std::string& what, const Opened& got) {
    if (ok) return;
    ++failures;
    std::printf("%s: listed in '%s', loaded in '%s'\n", what.c_str(), got.listed.c_str(), got.loaded.c_str());
  };
  for (auto& site : sites) {
    for (bool in_strip : {true, false}) {
      WebContents page{&site}, guest{&sites[0], &page}, neighbour{&sites[2]};
      Browser browser{&profile, {{&neighbour}}};
      if (in_strip) browser.strip.tabs.push_back(&page);
      for (const char* scheme : {"https", "about", "data", "chrome"}) {
        const std::string what = std::string(scheme) + " from '" + site.partition.config.domain +
                                 (in_strip ? "'" : "' in another strip");
        const Opened named = Open(&browser, &other, nullptr, &page, nullptr, {scheme});
        expect(named.loaded == named.listed, "openerTabId, " + what, named);
        const Opened pdf = Open(&browser, &viewer, &guest, nullptr, &sites[0], {scheme});
        expect(pdf.loaded == pdf.listed, "a link in a PDF, " + what, pdf);
      }
      const Opened own = Open(&browser, &other, nullptr, &page, nullptr, {"chrome-extension"});
      expect(own.loaded.empty(), "an extension's own page keeps the extension's storage", own);
      const Opened unnamed = Open(&browser, &other, nullptr, nullptr, nullptr, {"https"});
      expect(unnamed.loaded.empty() && unnamed.listed.empty(), "no opener", unnamed);
    }
  }
  Browser browser{&profile, {}};
  const Opened link = Open(&browser, nullptr, nullptr, nullptr, &sites[1], {"https"});
  expect(link.loaded == work, "a page's own link keeps its container", link);
  const Opened foreign = Open(&browser, nullptr, nullptr, nullptr, &foreign_site, {"https"});
  expect(foreign.loaded.empty(), "another profile's page lends no container", foreign);
  return failures != 0;
}
"""


if __name__ == "__main__":
    unittest.main()
