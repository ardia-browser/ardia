import pathlib
import shutil
import tempfile
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent
MAC = TESTS.parents[5] / "ardiacore/src/ardia/core/ardiacore_tab_extensions.mm"
WATCH = TESTS.parent / "ac_extension_actions.cc"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class ExtensionActionTests(unittest.TestCase):
    def run_scenario(self, source):
        with tempfile.TemporaryDirectory(prefix="ardia-actions-") as directory:
            main = pathlib.Path(directory) / "main.cc"
            main.write_text(source)
            build_and_run(self, [main], [], "passed", directory)

    def test_badge_ticks_reuse_only_the_same_immutable_bitmap_view(self):
        source = MAC.read_text()
        source = source[source.index("struct ActionIcon {"):source.index("}\n\n@implementation")]
        source = source.replace("NSString*", "std::string").replace('@""', '""')
        self.run_scenario(ICON_STUBS + source + ICON_SCENARIO)

    def test_action_watch_batches_per_profile_without_starving_updates(self):
        source = WATCH.read_text()
        callbacks = source[source.index("  void OnExtensionActionUpdated("):source.index("  void OnPanelOptionsChanged(")]
        fields = source[source.index("  base::OneShotTimer action_timer_"):source.index("  base::OneShotTimer registry_timer_")]
        self.run_scenario(WATCH_STUBS + callbacks.replace(" override", "") + fields + WATCH_SCENARIO)


ICON_STUBS = r"""
#include <cassert>
#include <cstdint>
#include <iostream>
#include <map>
#include <optional>
#include <string>
#include <vector>

struct SkBitmap {
  uint32_t generation = 1;
  int pixels = 1, metadata = 1, stride = 128;
  bool immutable = true;
  bool drawsNothing() const { return !pixels; }
  uint32_t getGenerationID() const { return generation; }
  bool isImmutable() const { return immutable; }
  const SkBitmap* pixelRef() const { return this; }
  int height() const { return 32; }
  size_t rowBytes() const { return stride; }
  int getPixels() const { return pixels; }
  int info() const { return metadata; }
};

namespace base {
template<class K, class V>
struct LRUCache : std::map<K, V> {
  size_t limit;
  explicit LRUCache(size_t n) : limit(n) { assert(n <= 64); }
  auto Get(K key) { return this->find(key); }
  void Put(K key, V value) {
    this->insert_or_assign(key, value);
    if (this->size() > limit) this->erase(this->begin());
  }
};
template<class T>
struct NoDestructor {
  T value;
  explicit NoDestructor(size_t n) : value(n) {}
  T* operator->() { return &value; }
};
std::string Base64Encode(const std::vector<uint8_t>& png) { return std::to_string(png.at(0)); }
}
std::string NS(std::string url) { return url; }
int calls = 0;
bool fail = false;
namespace gfx {
struct ImageSkiaRep {
  SkBitmap bitmap;
  const SkBitmap& GetBitmap() const { return bitmap; }
};
struct Image : ImageSkiaRep {
  bool IsEmpty() const { return false; }
  const Image* ToImageSkia() const { return this; }
  const ImageSkiaRep& GetRepresentation(float scale) const { assert(scale == 2); return *this; }
};
namespace PNGCodec {
std::optional<std::vector<uint8_t>> EncodeBGRASkBitmap(const SkBitmap&, bool) {
  ++calls;
  if (fail) return std::nullopt;
  return std::vector<uint8_t>{static_cast<uint8_t>(calls)};
}
}
}
"""

ICON_SCENARIO = r"""
int main() {
  gfx::Image image;
  auto url = [&] { return PngDataURL(image); };
  for (int i = 0; i < 1000; ++i) assert(url() == "data:image/png;base64,1");
  assert(calls == 1);
  auto& bitmap = image.bitmap;
  ++bitmap.pixels;
  url();
  ++bitmap.metadata;
  url();
  ++bitmap.generation;
  url();
  assert(calls == 4);
  bitmap.immutable = false;
  url();
  url();
  bitmap.immutable = true;
  bitmap.stride = 4096;
  url();
  url();
  assert(calls == 8);
  bitmap.stride = 128;
  ++bitmap.generation;
  fail = true;
  assert(url().empty());
  fail = false;
  assert(!url().empty() && calls == 10);
  for (int i = 0; i < 64; ++i) {
    ++bitmap.generation;
    url();
  }
  bitmap.generation = 3;
  url();
  assert(calls == 75);
  std::cout << "passed";
}
"""

WATCH_STUBS = r"""
#include <cassert>
#include <functional>
#include <iostream>
#include <set>
#include <string>
#include <utility>
#include <vector>

inline constexpr int FROM_HERE = 0;
namespace base {
int now = 1000;
using TimeDelta = int;
int Milliseconds(int n) { return n; }
struct TimeTicks {
  int value = 0;
  static TimeTicks Now() { return {now}; }
  auto operator<=>(const TimeTicks&) const = default;
  int operator-(TimeTicks other) const { return value - other.value; }
  TimeTicks operator+(int ms) const { return {value + ms}; }
};
auto BindOnce(auto method, auto self) { return std::bind_front(method, self); }
struct OneShotTimer {
  std::function<void()> pending;
  int due = 0;
  bool IsRunning() const { return !!pending; }
  void Start(int, int delay, std::function<void()> callback) {
    assert(!pending && delay >= 0);
    due = now + delay;
    pending = callback;
  }
  void Stop() { pending = {}; }
  void Fire() { assert(now == due); std::exchange(pending, {})(); }
};
}
namespace extensions {
using ExtensionId = std::string;
struct ExtensionAction {
  ExtensionId id;
  ExtensionId extension_id() const { return id; }
};
}
namespace content { struct WebContents {}; struct BrowserContext {}; }
struct ActionWatch {
  ActionWatch& weak_factory_ = *this;
  ActionWatch* GetWeakPtr() { return this; }
  ActionWatch* dispatcher_ = this;
  void RemoveObserver(ActionWatch*) {}
  std::vector<std::string> events;
  void Emit(std::string id, std::string kind) {
    assert(kind == "action");
    events.push_back(id);
  }
"""

WATCH_SCENARIO = r"""
};
int main() {
  extensions::ExtensionAction a{"a"}, b{"b"};
  content::WebContents tab;
  for (int mask = 0; mask < 256; ++mask) {
    base::now = 1000;
    ActionWatch watch, other;
    watch.OnExtensionActionUpdated(nullptr, nullptr, nullptr);
    assert(!watch.action_timer_.IsRunning());
    for (int i = 0; i < 20; ++i) watch.OnExtensionActionUpdated(&a, &tab, nullptr);
    assert(watch.events.empty());
    watch.action_timer_.Fire();
    assert(watch.events == std::vector<std::string>{"a"});
    watch.events.clear();
    std::set<std::string> expected;
    for (int i = 0; i < 8; ++i) {
      base::now += 18;
      auto* action = (mask & (1 << i)) ? &a : &b;
      expected.insert(action->id);
      watch.OnExtensionActionUpdated(action, nullptr, nullptr);
    }
    assert(watch.events.empty());
    other.OnExtensionActionUpdated(&a, nullptr, nullptr);
    other.action_timer_.Fire();
    assert(other.events == std::vector<std::string>{"a"});
    base::now = 1150;
    watch.action_timer_.Fire();
    assert(watch.events == std::vector<std::string>(expected.begin(), expected.end()));
    watch.OnExtensionActionUpdated(&b, &tab, nullptr);
    watch.OnShuttingDown();
    assert(!watch.action_timer_.IsRunning() && watch.pending_actions_.empty());
  }
  std::cout << "passed";
}
"""


if __name__ == "__main__":
    unittest.main()
