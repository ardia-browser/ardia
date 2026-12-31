#pragma once
#include <cstdint>
#include "url/gurl.h"
namespace blocked_content {
class UrlListManager {
 public:
  class Observer {
   public:
    virtual ~Observer() = default;
    virtual void BlockedUrlAdded(int32_t, const GURL&) {}
  };
  void AddObserver(Observer*) {}
  void RemoveObserver(Observer*) {}
};
}
