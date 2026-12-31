#pragma once
#include "url/gurl.h"
namespace content {
class NavigationEntry {
 public:
  explicit NavigationEntry(GURL u = {}) : url(std::move(u)) {}
  bool IsInitialEntry() const { return false; }
  int GetUniqueID() const { return 1; }
  const GURL& GetURL() const { return url; }
  GURL url;
};
}
