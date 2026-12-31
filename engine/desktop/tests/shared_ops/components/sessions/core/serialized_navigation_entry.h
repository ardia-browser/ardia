#pragma once
#include <string>
#include "base/pickle.h"
#include "url/gurl.h"
namespace sessions {
class SerializedNavigationEntry {
 public:
  bool ReadFromPickle(base::PickleIterator* it) {
    std::string spec;
    if (!it->ReadString(&spec)) return false;
    url_ = GURL(std::move(spec));
    return true;
  }
  const GURL& virtual_url() const { return url_; }
 private:
  GURL url_;
};
}
