#pragma once
#include <string>
#include "url/origin.h"
class ContentSettingsPattern {
 public:
  ContentSettingsPattern() = default;
  explicit ContentSettingsPattern(std::string spec) : spec_(std::move(spec)) {}
  static ContentSettingsPattern Wildcard() { return ContentSettingsPattern("*"); }
  static ContentSettingsPattern FromURLNoWildcard(const GURL& url) {
    return ContentSettingsPattern(url::Origin::Create(url).Serialize() + (url.scheme() == "https" ? ":443" : ":80"));
  }
  bool operator==(const ContentSettingsPattern&) const = default;
  std::string ToString() const { return spec_; }

 private:
  std::string spec_;
};
