#include <cassert>
#include <cstdint>
#include <functional>
#include <map>
#include <set>
#include <string>
#include <variant>

struct Url {
  std::string value;
  std::string spec() const { return value; }
};

namespace content {
struct OpenURLParams {
  std::string url;
};
struct WebContents {
  std::string key;
  std::string url;
  std::function<void(const OpenURLParams&)> opens;
  Url GetVisibleURL() const { return {url}; }
  WebContents* GetFirstWebContentsInLiveOriginalOpenerChain() { return nullptr; }
  void OpenURL(const OpenURLParams& params, std::function<void()>) { opens(params); }
};
}

namespace base {
struct DictValue {
  std::map<std::string, std::variant<bool, std::string>> values;
  template <typename T>
  void Set(const std::string& name, T value) {
    values[name] = std::move(value);
  }
  DictValue Clone() const { return *this; }
  bool Flag(const std::string& name) const { return std::get<bool>(values.at(name)); }
};
template <>
void DictValue::Set(const std::string&, DictValue) {}
std::string NumberToString(uint64_t value) { return std::to_string(value); }
template <typename T>
struct AutoReset {
  AutoReset(T* target, T value) : target_(target), before_(*target) { *target = value; }
  ~AutoReset() { *target_ = before_; }
  T* target_;
  T before_;
};
}

namespace tabs {
struct TabInterface {
  content::WebContents* contents;
  content::WebContents* GetContents() { return contents; }
};
}

struct Browser {};
struct TabStripModel {
  tabs::TabInterface opener;
  tabs::TabInterface* GetOpenerOfTabAt(int) { return &opener; }
};
struct DesktopTabObserver {
  content::WebContents* contents;
  std::string key() const { return contents->key; }
  std::string profile_name() const { return ""; }
  static int TabIdOf(content::WebContents*) { return 7; }
  static DesktopTabObserver* FromWebContents(content::WebContents* contents) {
    static DesktopTabObserver observer;
    observer.contents = contents;
    return &observer;
  }
};
struct DesktopOpening {
  Browser* browser = nullptr;
  bool popup = false;
  base::DictValue bounds;
};
struct DesktopOpenedTab {
  base::DictValue payload;
  bool popup = false;
  bool foreground = false;
  bool foreign = false;
  std::string opener_key;
};
struct OpenedByUser {
  static const OpenedByUser* FromWebContents(content::WebContents* contents) {
    static const OpenedByUser opened;
    return contents->url == "https://b.example/" ? &opened : nullptr;
  }
};
void WatchPostedDocuments(content::WebContents*) {}
const std::string kDesktopOfferedPrefix = "offered:";

struct DesktopHostCore {
  std::set<Browser*> foreign_;
  DesktopOpening opening_;
  DesktopOpenedTab BuildOpenedTab(Browser* browser, TabStripModel* model, content::WebContents* contents, int index,
                                  bool foreground, uint64_t parent, const std::string& profile_name);
};

bool (*g_ardia_open_link_in_split)(content::WebContents* page, const content::OpenURLParams& params) = nullptr;

SHIPPED_CODE;

int main() {
  DesktopHostCore core;
  Browser browser;
  content::WebContents page{"page", "https://a.example/", {}};
  TabStripModel model{{&page}};
  content::WebContents other{"other", "https://other.example/", {}};
  TabStripModel other_model{{&other}};
  const auto offer = [&](TabStripModel& from, const std::string& url) {
    content::WebContents link{"", url, {}};
    return core.BuildOpenedTab(&browser, &from, &link, 1, false, 0, "");
  };
  int opened = 0;
  page.opens = [&](const content::OpenURLParams& params) {
    ++opened;
    assert(!offer(other_model, "https://other.example/popup").payload.Flag("split"));
    const DesktopOpenedTab link = offer(model, params.url);
    assert(link.payload.Flag("split"));
    assert(link.payload.Flag("userGesture"));
    assert(!link.payload.Flag("foreground"));
    assert(link.opener_key == "page");
    assert(!offer(model, "https://a.example/popup").payload.Flag("split"));
  };
  InstallDesktopSplitLinks();
  assert(g_ardia_open_link_in_split(&page, {"https://b.example/"}));
  assert(opened == 1);
  assert(!offer(model, "https://c.example/").payload.Flag("split"));

  page.opens = [&](const content::OpenURLParams&) { ++opened; };
  assert(g_ardia_open_link_in_split(&page, {"https://blocked.example/"}));
  assert(opened == 2);
  assert(!offer(model, "https://c.example/").payload.Flag("split"));

  page.key.clear();
  assert(!g_ardia_open_link_in_split(&page, {"https://b.example/"}));
  assert(opened == 2);
}
