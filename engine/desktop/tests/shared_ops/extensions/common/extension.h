#pragma once
#include <string>
namespace extensions {
class Extension {
 public:
  std::string id_;
  std::string name_;
  std::string version_;
  const std::string& id() const { return id_; }
  const std::string& name() const { return name_; }
  std::string VersionString() const { return version_; }
};
}
