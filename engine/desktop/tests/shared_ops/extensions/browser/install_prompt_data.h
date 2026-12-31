#pragma once
#include <string>
#include <vector>
#include "extensions/common/extension.h"
#include "ui/gfx/image/image.h"
namespace extensions {
class InstallPromptData {
 public:
  enum PromptType { INSTALL_PROMPT, RE_ENABLE_PROMPT, PERMISSIONS_PROMPT, EXTERNAL_INSTALL_PROMPT, REMOTE_INSTALL_PROMPT, REPAIR_PROMPT, OTHER_PROMPT };
  const Extension* extension() const { return extension_; }
  PromptType type() const { return type_; }
  size_t GetPermissionCount() const { return permissions_.size(); }
  std::u16string GetPermission(size_t i) const { return permissions_[i]; }
  const gfx::Image& icon() const { return icon_; }
  const Extension* extension_ = nullptr;
  PromptType type_ = INSTALL_PROMPT;
  std::vector<std::u16string> permissions_;
  gfx::Image icon_;
};
}
