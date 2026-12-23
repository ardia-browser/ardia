#pragma once
#include <string>
namespace extensions {
class Extension;
class ManagementPolicy {
 public:
  bool UserMayModifySettings(const Extension* extension, std::u16string* error) const;
};
}
