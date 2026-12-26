#pragma once
#include <string>
#include <utility>
#include "base/memory/ref_counted.h"
#include "extensions/common/permissions/permissions_data.h"
namespace extensions {
class Extension : public base::RefCounted<Extension> {
 public:
  explicit Extension(std::string id) : id_(std::move(id)) {}
  ~Extension() = default;
  const std::string& id() const { return id_; }
  const PermissionsData* permissions_data() const { return &permissions_; }
  PermissionsData* mutable_permissions_data() { return &permissions_; }
  bool enabled = true;

 private:
  std::string id_;
  PermissionsData permissions_;
};
}
