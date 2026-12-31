#pragma once
#include <string>
#include "url/gurl.h"
namespace url {
class Origin {
 public:
  static Origin Create(const GURL& url) {
    Origin origin;
    if (url.is_valid()) origin.serialized_ = url.scheme() + "://" + url.host();
    return origin;
  }
  bool opaque() const { return serialized_.empty(); }
  std::string Serialize() const { return opaque() ? "null" : serialized_; }
  GURL GetURL() const { return GURL(serialized_ + "/"); }

 private:
  std::string serialized_;
};
}
