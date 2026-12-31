#pragma once
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include "base/files/file_path.h"
#include "base/functional/callback.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
namespace ardia::desktop {
using ProfileDirectoryFn = base::RepeatingCallback<std::optional<std::string>(std::string_view)>;
using ProfileDisplayNameFn = base::RepeatingCallback<std::string(std::string_view)>;
struct ParsedDesktopProfile {
  std::string directory;
  bool off_the_record = false;
};
inline std::optional<ParsedDesktopProfile> ParseDesktopProfile(std::string_view name, ProfileDirectoryFn = {}) {
  ParsedDesktopProfile p;
  std::string_view orig = name;
  if (auto at = name.find('@'); at != std::string_view::npos) {
    p.off_the_record = true;
    orig = name.substr(at + 1);
  }
  if (orig.empty() || orig == "Default") p.directory = "Default";
  else p.directory = "Profile " + std::string(orig);
  return p;
}
inline base::FilePath DesktopProfilePath(ProfileManager* manager, const ParsedDesktopProfile& parsed) {
  return manager->user_data_dir().Append(base::FilePath(parsed.directory));
}
inline std::string DesktopNameOfProfile(Profile* profile, ProfileDisplayNameFn = {}, std::string_view = "@") {
  if (!profile) return "";
  std::string base = profile->GetOriginalProfile()->GetPath().BaseName().value();
  if (base == "Default") return "";
  if (base.starts_with("Profile ")) return base.substr(8);
  return base;
}
class DesktopPrivateSessions {
 public:
  static DesktopPrivateSessions* Get() {
    static DesktopPrivateSessions sessions;
    return &sessions;
  }
  bool IsReleased(std::string_view name) const { return released_.contains(std::string(name)); }
  bool IsEnding(Profile* profile) const { return ending_.contains(profile); }
  std::set<std::string> released_;
  std::set<Profile*> ending_;
};
}
