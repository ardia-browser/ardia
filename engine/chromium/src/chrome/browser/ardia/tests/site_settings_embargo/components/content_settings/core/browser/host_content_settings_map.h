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
  bool IsOffTheRecord() const { return parent_ != nullptr; }
  ContentSetting GetContentSetting(const GURL& primary_url, const GURL& secondary_url, ContentSettingsType type) const {
    auto direct = direct_values_.find({primary_url.spec(), type});
    if (direct != direct_values_.end()) return direct->second;
    auto found = values_.find({url::Origin::Create(primary_url).Serialize(), type});
    if (found != values_.end()) return found->second;
    return parent_ ? parent_->GetContentSetting(primary_url, secondary_url, type) : CONTENT_SETTING_ASK;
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
  std::vector<ContentSettingPatternSource> GetSettingsForOneType(ContentSettingsType type) const {
    std::vector<ContentSettingPatternSource> rules;
    for (const auto& [key, setting] : values_) {
      if (key.second != type) continue;
      rules.push_back(ContentSettingPatternSource{
          .primary_pattern = ContentSettingsPattern(key.first),
          .secondary_pattern = ContentSettingsPattern("*"),
          .source = content_settings::mojom::ProviderType::kPrefProvider,
          .incognito = IsOffTheRecord(),
          .setting = setting,
      });
    }
    if (parent_) {
      const auto inherited = parent_->GetSettingsForOneType(type);
      rules.insert(rules.end(), inherited.begin(), inherited.end());
    }
    return rules;
  }
  HostContentSettingsMap* parent_ = nullptr;
  std::map<std::pair<std::string, ContentSettingsType>, ContentSetting> values_;
  std::map<std::pair<std::string, ContentSettingsType>, ContentSetting> direct_values_;
  std::set<content_settings::Observer*> observers_;
};
