#include <cassert>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace extension_misc { constexpr int kCurrentWindowId = -2; }
namespace content { struct WebContents {}; }
struct Profile { Profile* get() const { return const_cast<Profile*>(this); } };
struct ExtensionFunction { std::optional<int> current; };

Profile regular;
Profile private_one;
content::WebContents page;

struct Contents {
  explicit operator bool() const { return true; }
  content::WebContents* get() const { return &page; }
};
struct WindowRecord { int id; const Profile& profile; std::vector<int> tabs; };
struct Model {
  const WindowRecord* Find(int id) const {
    for (const WindowRecord& window : windows) {
      if (window.id == id) return &window;
    }
    return nullptr;
  }
  std::vector<WindowRecord> windows{{1, regular, {10, 11}}, {2, regular, {}}, {3, regular, {30}}, {9, private_one, {90}}};
  std::map<int, Contents> contents{{10, {}}, {11, {}}, {30, {}}, {90, {}}};
  std::map<int, std::pair<size_t, int>> where{{10, {0, 0}}, {11, {0, 1}}, {30, {2, 0}}, {90, {3, 0}}};
};
struct Registry { const Model& Current() { return model; } Model model; };
Registry& TheRegistry() { static Registry registry; return registry; }
bool Active() { return true; }
bool VisibleTo(ExtensionFunction*, const Profile* profile) { return profile == &regular; }
std::optional<int> CurrentWindowId(ExtensionFunction* function) { return function->current; }

@@CHECKS@@

int main() {
  constexpr int kCurrent = extension_misc::kCurrentWindowId;
  const std::string empty = "The specified window has no web tab.";
  const std::string elsewhere = "The specified tab does not belong to the specified window.";
  ExtensionFunction in_full{1}, in_empty{2}, nowhere{std::nullopt};

  assert(SeenWindowId(&in_full, kCurrent) == 1 && SeenWindowId(&in_empty, kCurrent) == 2);
  assert(!SeenWindowId(&nowhere, kCurrent) && !SeenWindowId(&in_full, 9) && !SeenWindowId(&in_full, 404));
  assert(HasNoWebTab(&in_full, 2) && HasNoWebTab(&in_empty, kCurrent));
  for (int window : {kCurrent, 1, 3, 9, 404}) assert(!HasNoWebTab(&in_full, window));
  assert(!HasNoWebTab(&nowhere, kCurrent));

  struct Case {
    ExtensionFunction& caller;
    std::optional<int> tab, window;
    std::optional<std::string> refusal;
    std::optional<int> goes_on_with;
  };
  const std::optional<int> none;
  for (const Case& test : std::vector<Case>{
           {in_full, none, 1, {}, 1},         {in_full, none, kCurrent, {}, kCurrent},
           {in_full, none, 2, empty, 2},      {in_empty, none, kCurrent, empty, kCurrent},
           {in_full, none, 9, {}, 9},         {in_full, none, 404, {}, 404},
           {nowhere, none, kCurrent, {}, kCurrent}, {in_full, 10, none, {}, none},
           {in_full, 10, 1, {}, none},        {in_full, 11, 1, {}, none},
           {in_full, 11, kCurrent, {}, none}, {in_full, 30, 1, elsewhere, 1},
           {in_full, 30, kCurrent, elsewhere, kCurrent}, {in_full, 10, 2, empty, 2},
           {in_empty, 10, kCurrent, empty, kCurrent}, {in_full, 90, 1, {}, 1},
           {in_full, 404, 1, {}, 1},          {in_full, 10, 9, {}, 9},
           {in_full, 90, 9, {}, 9},           {nowhere, 10, kCurrent, {}, kCurrent}}) {
    std::optional<int> window = test.window;
    assert(RefusePanelClose(&test.caller, test.tab, window) == test.refusal);
    assert(window == test.goes_on_with);
  }
}
