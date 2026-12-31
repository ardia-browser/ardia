#pragma once
#include <memory>
#include <vector>
#include "components/sessions/core/serialized_navigation_entry.h"
#include "content/public/browser/navigation_entry.h"
class Profile;
namespace sessions {
class ContentSerializedNavigationBuilder {
 public:
  static std::vector<std::unique_ptr<content::NavigationEntry>> ToNavigationEntries(
      const std::vector<SerializedNavigationEntry>& navs, Profile*) {
    std::vector<std::unique_ptr<content::NavigationEntry>> out;
    for (const auto& n : navs) out.push_back(std::make_unique<content::NavigationEntry>(n.virtual_url()));
    return out;
  }
};
}
