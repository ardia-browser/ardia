#pragma once
#include <string>
#include "url/gurl.h"
class ContentSettingsPattern {
 public:
  ContentSettingsPattern() = default;
  explicit ContentSettingsPattern(std::string spec) : spec_(std::move(spec)) {}
  static ContentSettingsPattern Wildcard() { return ContentSettingsPattern("*"); }
  static ContentSettingsPattern FromURLNoWildcard(const GURL& url) {
    const std::string port = url.port().empty() ? (url.scheme() == "https" ? "443" : "80") : url.port();
    return ContentSettingsPattern(url.scheme() + "://" + url.host() + ":" + port);
  }
  bool operator==(const ContentSettingsPattern&) const = default;
  std::string ToString() const { return spec_; }

 private:
  std::string spec_;
};
