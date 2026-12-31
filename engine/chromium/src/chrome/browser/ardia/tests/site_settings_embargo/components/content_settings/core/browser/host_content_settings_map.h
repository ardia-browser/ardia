#pragma once
#include <map>
#include <set>
#include <string>
#include <utility>
#include <vector>
#include "components/content_settings/core/browser/content_settings_observer.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "url/gurl.h"
#include "url/origin.h"
class HostContentSettingsMap {
 public:
  void AddObserver(content_settings::Observer* observer) { observers_.insert(observer); }
  void RemoveObserver(content_settings::Observer* observer) { observers_.erase(observer); }
  bool IsOffTheRecord() const { return off_the_record_; }
  ContentSetting GetContentSetting(const GURL& primary_url, const GURL& secondary_url, ContentSettingsType type) const {
    auto found = values_.find({url::Origin::Create(primary_url).Serialize(), type});
    if (found != values_.end()) return found->second;
    if (type != ContentSettingsType::COOKIES) return CONTENT_SETTING_ASK;
    for (const auto& rule : cookie_rules) {
      if (secondary_url.is_valid() && rule.primary_pattern == ContentSettingsPattern::Wildcard() &&
          rule.secondary_pattern == ContentSettingsPattern::FromURLNoWildcard(secondary_url)) return rule.setting;
    }
    return CONTENT_SETTING_BLOCK;
  }
  void SetContentSettingDefaultScope(const GURL& primary_url,
                                     const GURL&,
                                     ContentSettingsType type,
                                     ContentSetting setting) {
    const std::string origin = url::Origin::Create(primary_url).Serialize();
    if (setting == CONTENT_SETTING_DEFAULT) {
      values_.erase({origin, type});
    } else {
      values_[{origin, type}] = setting;
    }
    for (content_settings::Observer* observer : observers_) {
      observer->OnContentSettingChanged(ContentSettingsPattern(origin), ContentSettingsPattern("*"),
                                        ContentSettingsTypeSet(type));
    }
  }
  std::vector<ContentSettingPatternSource> cookie_rules;
  void SetContentSettingCustomScope(const ContentSettingsPattern& primary,
                                    const ContentSettingsPattern& secondary,
                                    ContentSettingsType type,
                                    ContentSetting setting) {
    if (type != ContentSettingsType::COOKIES) return;
    std::erase_if(cookie_rules, [&](const auto& rule) {
      return rule.primary_pattern == primary && rule.secondary_pattern == secondary;
    });
    if (setting != CONTENT_SETTING_DEFAULT) {
      cookie_rules.push_back({.primary_pattern = primary, .secondary_pattern = secondary, .setting = setting});
    }
    for (auto* observer : observers_) {
      observer->OnContentSettingChanged(primary, secondary, ContentSettingsTypeSet(type));
    }
  }
  std::vector<ContentSettingPatternSource> GetSettingsForOneType(ContentSettingsType type) const {
    std::vector<ContentSettingPatternSource> rules;
    for (const auto& [key, setting] : values_) {
      if (key.second != type) continue;
      rules.push_back(ContentSettingPatternSource{
          .primary_pattern = ContentSettingsPattern(key.first),
          .secondary_pattern = ContentSettingsPattern("*"),
          .source = content_settings::mojom::ProviderType::kPrefProvider,
          .incognito = off_the_record_,
          .setting = setting,
      });
    }
    if (type == ContentSettingsType::COOKIES) rules.insert(rules.end(), cookie_rules.begin(), cookie_rules.end());
    return rules;
  }
  bool off_the_record_ = false;
  std::map<std::pair<std::string, ContentSettingsType>, ContentSetting> values_;
  std::set<content_settings::Observer*> observers_;
};
