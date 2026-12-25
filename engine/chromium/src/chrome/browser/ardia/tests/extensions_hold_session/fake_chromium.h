#pragma once

#include <cassert>
#include <cstddef>
#include <cstdio>
#include <deque>
#include <map>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace base {

class Value {
 public:
  Value() = default;
  explicit Value(bool flag) : text(flag ? "true" : "false") {}
  std::string text = "null";
};

class DictValue {
 public:
  DictValue&& Set(std::string_view key, Value value) && {
    values[std::string(key)] = std::move(value);
    return std::move(*this);
  }
  std::map<std::string, Value> values;
};

}

namespace extensions {

namespace mojom {
enum class APIPermissionID { kPrivacy, kOther };
}

enum class Location { kInternal, kComponent };

struct Manifest {
  static bool IsComponentLocation(Location location) {
    return location == Location::kComponent;
  }
};

class APIPermissionSet {
 public:
  std::size_t count(mojom::APIPermissionID id) const {
    for (mojom::APIPermissionID held : held_) {
      if (held == id) return 1;
    }
    return 0;
  }
  std::vector<mojom::APIPermissionID> held_;
};

class PermissionSet {
 public:
  const APIPermissionSet& apis() const { return apis_; }
  APIPermissionSet apis_;
};

class Extension {
 public:
  const std::string& id() const { return id_; }
  Location location() const { return location_; }

  std::string id_;
  Location location_ = Location::kInternal;
  PermissionSet required_;
  PermissionSet optional_;
};

struct PermissionsParser {
  static const PermissionSet& GetRequiredPermissions(const Extension* extension) {
    return extension->required_;
  }
  static const PermissionSet& GetOptionalPermissions(const Extension* extension) {
    return extension->optional_;
  }
};

class ExtensionSet {
 public:
  class Iterator {
   public:
    explicit Iterator(const Extension* at) : at_(at) {}
    const Extension* operator*() const { return at_; }
    Iterator& operator++() {
      ++at_;
      return *this;
    }
    bool operator!=(const Iterator& other) const { return at_ != other.at_; }

   private:
    const Extension* at_;
  };
  Iterator begin() const { return Iterator(items.data()); }
  Iterator end() const { return Iterator(items.data() + items.size()); }
  std::vector<Extension> items;
};

class SessionStorageManager;

}

struct Profile {
  extensions::ExtensionSet enabled;
  extensions::SessionStorageManager* session = nullptr;
};

namespace extensions {

struct ExtensionRegistry {
  static ExtensionRegistry* Get(Profile* profile) {
    static ExtensionRegistry registry;
    registry.profile = profile;
    return &registry;
  }
  const ExtensionSet& enabled_extensions() const { return profile->enabled; }
  Profile* profile = nullptr;
};

class SessionStorageManager {
 public:
  static SessionStorageManager* GetForBrowserContext(Profile* profile) {
    return profile->session;
  }
  std::vector<std::string> GetKeys(const std::string& extension_id) const {
    auto found = keys_by_extension.find(extension_id);
    return found == keys_by_extension.end() ? std::vector<std::string>{}
                                            : found->second;
  }
  std::map<std::string, std::vector<std::string>> keys_by_extension;
};

}

namespace ardia {

using Answers = std::deque<std::string>;

class Reply {
 public:
  explicit Reply(Answers* answers) : answers_(answers) {}
  Reply(Reply&& other)
      : answers_(other.answers_),
        waiting_(std::exchange(other.waiting_, false)) {}
  ~Reply() {
    if (waiting_) Error("no reply");
  }
  void Send(base::DictValue result) {
    assert(waiting_ && result.values.size() == 1);
    waiting_ = false;
    answers_->push_back(result.values.begin()->first + "=" +
                        result.values.begin()->second.text);
  }
  void Error(std::string_view message) {
    waiting_ = false;
    answers_->push_back("error=" + std::string(message));
  }

 private:
  Answers* answers_;
  bool waiting_ = true;
};

class Call {
 public:
  Call(Profile* profile, Answers* answers) : profile_(profile), reply_(answers) {}
  Profile* profile() const { return profile_; }
  Reply TakeReply() { return std::move(reply_); }

 private:
  Profile* profile_;
  Reply reply_;
};

}

#define AC_PROFILE_CALL(name) void name(ardia::Call& call)
