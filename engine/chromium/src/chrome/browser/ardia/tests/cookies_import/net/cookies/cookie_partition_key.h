#pragma once
#include <optional>
#include <string>
#include "base/types/expected.h"
#include "net/base/schemeful_site.h"
#include "url/gurl.h"
namespace net {
class CookiePartitionKey {
 public:
  static base::expected<std::optional<CookiePartitionKey>, std::string> FromStorage(const std::string& site,
                                                                                     bool cross_site) {
    if (site.empty()) return std::optional<CookiePartitionKey>();
    CookiePartitionKey key;
    key.site_ = SchemefulSite(GURL(site));
    key.cross_site = cross_site;
    return std::optional<CookiePartitionKey>(key);
  }
  const SchemefulSite& site() const { return site_; }
  bool IsSerializeable() const { return site_.GetURL().is_valid(); }
  bool operator==(const CookiePartitionKey&) const = default;
  SchemefulSite site_;
  bool cross_site = false;
};
}
