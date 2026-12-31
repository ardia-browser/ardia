#pragma once
#include <string>
#include "base/memory/ref_counted.h"
namespace content {
struct SiteInstance : base::RefCounted<SiteInstance> {
  explicit SiteInstance(std::string c = {}) : container(std::move(c)) {}
  std::string container;
};
}
