#pragma once
#include <map>
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/content_settings_types.h"
class HostContentSettingsMap {
 public:
  void SetDefaultContentSetting(ContentSettingsType type, ContentSetting setting) {
    settings_[type] = setting;
  }
  std::map<ContentSettingsType, ContentSetting> settings_;
};
