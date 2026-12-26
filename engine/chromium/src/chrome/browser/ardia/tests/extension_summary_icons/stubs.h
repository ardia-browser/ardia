#pragma once

#include <cstdint>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

#include "base/values.h"

struct GURL {
  std::string text;
  const std::string& spec() const { return text; }
};

struct SkBitmap {
  int width = 0;
};

namespace base {
template <typename Signature>
struct OnceCallback;
template <typename... Args>
struct OnceCallback<void(Args...)> {
  std::function<void(Args...)> run;
  template <typename Function>
  OnceCallback(Function function) : run(std::move(function)) {}
  void Run(Args... args) && { run(std::move(args)...); }
};
template <typename Function, typename... Bound>
auto BindOnce(Function function, Bound... bound) {
  auto held = std::make_shared<std::tuple<Bound...>>(std::move(bound)...);
  return [function, held](auto&&... args) {
    std::apply([&](Bound&... values) { function(std::move(values)..., std::forward<decltype(args)>(args)...); }, *held);
  };
}
template <typename T>
struct ConcurrentCallbacks {
  std::shared_ptr<std::vector<T>> results = std::make_shared<std::vector<T>>();
  OnceCallback<void(T)> CreateCallback() {
    return [results = results](T value) { results->push_back(std::move(value)); };
  }
  void Done(OnceCallback<void(std::vector<T>)> done) && { std::move(done).Run(std::move(*results)); }
};
inline std::string Base64Encode(const std::vector<uint8_t>& bytes) { return std::string(bytes.begin(), bytes.end()); }
}

namespace gfx {
struct Size {
  Size(int, int) {}
};
struct ImageSkiaRep {
  float scale = 0;
  SkBitmap bitmap;
  const SkBitmap& GetBitmap() const { return bitmap; }
};
struct ImageSkia {
  std::vector<ImageSkiaRep> reps;
  const ImageSkiaRep& GetRepresentation(float scale) const {
    const ImageSkiaRep* larger = nullptr;
    const ImageSkiaRep* smaller = nullptr;
    for (const auto& rep : reps) {
      if (rep.scale >= scale && (!larger || rep.scale < larger->scale)) larger = &rep;
      if (rep.scale < scale && (!smaller || rep.scale > smaller->scale)) smaller = &rep;
    }
    return larger ? *larger : *smaller;
  }
};
struct Image {
  ImageSkia skia;
  bool IsEmpty() const { return skia.reps.empty(); }
  const ImageSkia* ToImageSkia() const { return &skia; }
};
struct PNGCodec {
  static std::optional<std::vector<uint8_t>> EncodeBGRASkBitmap(const SkBitmap& bitmap, bool) {
    if (!bitmap.width) return std::nullopt;
    const std::string text = std::to_string(bitmap.width);
    return std::vector<uint8_t>(text.begin(), text.end());
  }
};
}

struct ExtensionIconSet {
  enum class Match { kBigger, kSmaller };
  std::string path;
  std::string Get(int, Match) const { return path; }
};

namespace extensions {
namespace mojom {
enum class ManifestLocation { kInternal };
}
namespace api::developer_private {
enum class Location { kHeliumComponent, kUnpacked, kFromStore, kInstalledByDefault, kThirdParty, kUnknown };
inline std::string ToString(Location) { return "FROM_STORE"; }
}
struct ExtensionAction {
  static constexpr int kDefaultTabId = -1;
  gfx::Image set_icon;
  std::string GetTitle(int) const { return ""; }
  gfx::Image GetExplicitlySetIcon(int) const { return set_icon; }
  const ExtensionIconSet* default_icon() const { return nullptr; }
  gfx::Image GetPlaceholderIconImage() const { return {}; }
};
struct Version {
  std::string GetString() const { return "1.0"; }
};
struct Extension {
  std::string key;
  mutable ExtensionAction action;
  ExtensionIconSet icons{"packaged.png"};
  const std::string& id() const { return key; }
  const std::string& name() const { return key; }
  Version version() const { return {}; }
  std::string path() const { return ""; }
  mojom::ManifestLocation location() const { return mojom::ManifestLocation::kInternal; }
  bool is_extension() const { return true; }
  bool was_installed_by_default() const { return false; }
  bool was_installed_by_oem() const { return false; }
  GURL GetResourceURL(const std::string& path) const { return {path}; }
  std::string GetResource(const std::string& path) const { return path; }
};
struct ExtensionSet : std::vector<std::shared_ptr<const Extension>> {
  bool Contains(const std::string&) const { return true; }
};
}

struct Profile {
  extensions::ExtensionSet installed;
};

struct ToolbarActionsModel {
  static ToolbarActionsModel* Get(Profile*) { return nullptr; }
  bool actions_initialized() const { return false; }
  std::vector<std::string> pinned_action_ids() const { return {}; }
};

namespace extensions {
template <typename T>
struct ForProfile {
  Profile* profile = nullptr;
  static T* Get(Profile* profile) {
    static T service;
    service.profile = profile;
    return &service;
  }
};
struct ExtensionRegistry : ForProfile<ExtensionRegistry> {
  const ExtensionSet& enabled_extensions() const { return profile->installed; }
  const ExtensionSet& GenerateInstalledExtensionsSet() const { return profile->installed; }
};
struct ExtensionPrefs : ForProfile<ExtensionPrefs> {
  std::vector<std::string> GetPinnedExtensions() const { return {}; }
};
struct ExtensionActionManager : ForProfile<ExtensionActionManager> {
  ExtensionAction* GetExtensionAction(const Extension& extension) const { return &extension.action; }
};
struct SidePanelService : ForProfile<SidePanelService> {
  struct Options {
    std::optional<std::string> path;
    std::optional<bool> enabled;
  };
  Options GetOptions(const Extension&, std::optional<int>) const { return {}; }
};
struct ManagementPolicy {
  bool UserMayModifySettings(const Extension*, std::u16string*) const { return true; }
};
struct ExtensionSystem : ForProfile<ExtensionSystem> {
  ManagementPolicy policy;
  ManagementPolicy* management_policy() { return &policy; }
};
struct ExtensionManagement : ForProfile<ExtensionManagement> {
  bool UpdatesFromWebstore(const Extension&) const { return true; }
};
struct ExtensionManagementFactory {
  static ExtensionManagement* GetForBrowserContext(Profile* profile) { return ExtensionManagement::Get(profile); }
};
struct Manifest {
  static bool IsUBlockComponent(const std::string&) { return false; }
  static bool IsUnpackedLocation(mojom::ManifestLocation) { return false; }
  static bool IsExternalLocation(mojom::ManifestLocation) { return false; }
};
struct IconsInfo {
  static const ExtensionIconSet& GetIcons(const Extension* extension) { return extension->icons; }
};
struct OptionsPageInfo {
  static GURL GetOptionsPage(const Extension*) { return {}; }
};
struct ImageLoader : ForProfile<ImageLoader> {
  void LoadImageAsync(const Extension*, const std::string&, gfx::Size,
                      base::OnceCallback<void(const gfx::Image&)> done) const {
    std::move(done).Run(gfx::Image{{{{1.0f, {40}}}}});
  }
};
namespace util {
inline bool IsIncognitoEnabled(const std::string&, Profile*) { return false; }
}
namespace ui_util {
inline bool ShouldDisplayInExtensionSettings(const Extension&) { return true; }
}
inline GURL GetIconUrlFromImage(const gfx::Image& image) {
  std::string bytes;
  for (const auto& rep : image.skia.reps) {
    if (rep.scale == 1.0f) bytes = std::to_string(rep.bitmap.width);
  }
  return {"data:image/png;base64," + bytes};
}
}

namespace ardia {
struct Reply {
  base::DictValue* out;
  void Send(base::DictValue value) { *out = std::move(value); }
};
inline std::string PathToUTF8(const std::string& path) { return path; }
}
