// Copyright 2026 Ardia. Apache-2.0.

#include "chrome/browser/ardia/ac_auto_pip.h"
#include "chrome/browser/ardia/ac_engine.h"
#include "chrome/browser/ardia/ac_storage_clears.h"

#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/permissions/permission_decision_auto_blocker_factory.h"
#include "components/content_settings/core/browser/content_settings_info.h"
#include "components/content_settings/core/browser/content_settings_observer.h"
#include "components/content_settings/core/browser/content_settings_registry.h"
#include "components/content_settings/core/browser/content_settings_type_set.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/content_settings_pattern.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "components/permissions/permission_decision_auto_blocker.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace ardia {
namespace {

struct SettingType {
  const char* name;
  ContentSettingsType type;
};

constexpr SettingType kTypes[] = {
    {"popups", ContentSettingsType::POPUPS},
    {"camera", ContentSettingsType::MEDIASTREAM_CAMERA},
    {"microphone", ContentSettingsType::MEDIASTREAM_MIC},
    {"location", ContentSettingsType::GEOLOCATION},
    {"notifications", ContentSettingsType::NOTIFICATIONS},
    {"sound", ContentSettingsType::SOUND},
    {"autoplay", ContentSettingsType::AUTOPLAY},
    {"autoPictureInPicture", ContentSettingsType::AUTO_PICTURE_IN_PICTURE},
    {"javascript", ContentSettingsType::JAVASCRIPT},
    {"javascriptOptimizer", ContentSettingsType::JAVASCRIPT_OPTIMIZER},
    {"images", ContentSettingsType::IMAGES},
    {"clipboard", ContentSettingsType::CLIPBOARD_READ_WRITE},
    {"automaticDownloads", ContentSettingsType::AUTOMATIC_DOWNLOADS},
    {"cookies", ContentSettingsType::COOKIES},
    {"midi", ContentSettingsType::MIDI_SYSEX},
    {"sensors", ContentSettingsType::SENSORS},
    {"windowManagement", ContentSettingsType::WINDOW_MANAGEMENT},
    {"localFonts", ContentSettingsType::LOCAL_FONTS},
    {"idleDetection", ContentSettingsType::IDLE_DETECTION},
    {"storageAccess", ContentSettingsType::STORAGE_ACCESS},
    {"fileSystem", ContentSettingsType::FILE_SYSTEM_WRITE_GUARD},
    {"keyboardLock", ContentSettingsType::KEYBOARD_LOCK},
    {"pointerLock", ContentSettingsType::POINTER_LOCK},
    {"cameraPanTiltZoom", ContentSettingsType::CAMERA_PAN_TILT_ZOOM},
};

const SettingType* TypeNamed(std::string_view name) {
  for (const SettingType& type : kTypes) {
    if (name == type.name) {
      return &type;
    }
  }
  return nullptr;
}

const char* NameOf(ContentSettingsType type) {
  for (const SettingType& entry : kTypes) {
    if (entry.type == type) {
      return entry.name;
    }
  }
  return nullptr;
}

const char* ValueName(ContentSetting value) {
  switch (value) {
    case CONTENT_SETTING_ALLOW:
    case CONTENT_SETTING_SESSION_ONLY:
      return "allow";
    case CONTENT_SETTING_BLOCK:
      return "block";
    case CONTENT_SETTING_ASK:
      return "ask";
    default:
      return "default";
  }
}

std::optional<ContentSetting> ValueNamed(std::string_view name) {
  if (name == "allow") {
    return CONTENT_SETTING_ALLOW;
  }
  if (name == "block") {
    return CONTENT_SETTING_BLOCK;
  }
  if (name == "ask") {
    return CONTENT_SETTING_ASK;
  }
  if (name == "default") {
    return CONTENT_SETTING_DEFAULT;
  }
  return std::nullopt;
}

std::string Serialize(const GURL& site) {
  return url::Origin::Create(site).Serialize();
}

std::string OriginOfPattern(const ContentSettingsPattern& pattern) {
  const std::string spec = pattern.ToString();
  if (spec.find('*') != std::string::npos) {
    return std::string();
  }
  const GURL site = SiteOf(spec);
  return site.is_valid() ? Serialize(site) : std::string();
}

bool Registered(ContentSettingsType type) {
  return content_settings::ContentSettingsRegistry::GetInstance()->Get(type) !=
         nullptr;
}

HostContentSettingsMap* MapFor(Profile* profile) {
  return HostContentSettingsMapFactory::GetForProfile(profile);
}

bool UserException(HostContentSettingsMap* map,
                   const ContentSettingPatternSource& rule) {
  return rule.source == content_settings::mojom::ProviderType::kPrefProvider &&
         (!rule.incognito || map->IsOffTheRecord());
}

std::set<std::string> ExceptionOrigins(HostContentSettingsMap* map,
                                       ContentSettingsType type) {
  std::set<std::string> origins;
  if (!Registered(type)) {
    return origins;
  }
  for (const ContentSettingPatternSource& rule :
       map->GetSettingsForOneType(type)) {
    if (!UserException(map, rule)) {
      continue;
    }
    std::string origin = OriginOfPattern(rule.primary_pattern);
    if (!origin.empty()) {
      origins.insert(std::move(origin));
    }
  }
  return origins;
}

struct AutoPipBlocks {
  std::vector<GURL> origins;
  bool inherited_sibling = false;
};

AutoPipBlocks FindAutoPipBlocks(HostContentSettingsMap* map, const GURL& site) {
  AutoPipBlocks blocks;
  constexpr auto type = ContentSettingsType::AUTO_PICTURE_IN_PICTURE;
  if (!map || !Registered(type)) {
    return blocks;
  }
  const GURL target = SiteOf(site.spec());
  if (!target.is_valid()) {
    return blocks;
  }
  const std::string domain = RegistrableDomainOf(target);
  for (const auto& rule : map->GetSettingsForOneType(type)) {
    if (!UserException(map, rule) ||
        rule.GetContentSetting() != CONTENT_SETTING_BLOCK) {
      continue;
    }
    const std::string pattern = rule.primary_pattern.ToString();
    if (pattern.find('*') != std::string::npos) {
      continue;
    }
    GURL origin = SiteOf(pattern);
    if (!origin.is_valid() || RegistrableDomainOf(origin) != domain ||
        map->GetContentSetting(origin, origin, type) != CONTENT_SETTING_BLOCK) {
      continue;
    }
    if (map->IsOffTheRecord() && !rule.incognito &&
        origin.spec() != target.spec()) {
      blocks.inherited_sibling = true;
    } else {
      blocks.origins.push_back(std::move(origin));
    }
  }
  return blocks;
}

bool SetSiteSetting(HostContentSettingsMap* map,
                    const GURL& site,
                    ContentSettingsType type,
                    ContentSetting value) {
  if (type == ContentSettingsType::AUTO_PICTURE_IN_PICTURE &&
      value != CONTENT_SETTING_BLOCK) {
    const auto blocks = FindAutoPipBlocks(map, site);
    if (blocks.inherited_sibling && value != CONTENT_SETTING_DEFAULT) {
      return false;
    }
    for (const auto& blocked : blocks.origins) {
      if (blocked.spec() != site.spec()) {
        map->SetContentSettingDefaultScope(blocked, blocked, type,
                                           CONTENT_SETTING_DEFAULT);
      }
    }
  }
  map->SetContentSettingDefaultScope(site, site, type, value);
  return true;
}

class SiteSettingsState : public ProfileState,
                          public content_settings::Observer {
 public:
  explicit SiteSettingsState(Profile* profile) : ProfileState(profile) {
    observation_.Observe(MapFor(profile));
  }

 private:
  void Release() override {
    weak_factory_.InvalidateWeakPtrs();
    observation_.Reset();
  }

  void OnContentSettingChanged(
      const ContentSettingsPattern& primary_pattern,
      const ContentSettingsPattern& secondary_pattern,
      ContentSettingsTypeSet content_type_set) override {
    base::Value type;
    if (!content_type_set.ContainsAllTypes()) {
      const char* name = NameOf(content_type_set.GetType());
      if (!name) {
        return;
      }
      type = base::Value(name);
    }
    const std::string origin = OriginOfPattern(primary_pattern);
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE,
        base::BindOnce(
            [](base::WeakPtr<SiteSettingsState> state,
               base::DictValue payload) {
              if (state) {
                Emit("siteSettings.changed", state->profile(),
                     std::move(payload));
              }
            },
            weak_factory_.GetWeakPtr(),
            base::DictValue()
                .Set("origin",
                     origin.empty() ? base::Value() : base::Value(origin))
                .Set("type", std::move(type))));
  }

  base::ScopedObservation<HostContentSettingsMap, content_settings::Observer>
      observation_{this};
  base::WeakPtrFactory<SiteSettingsState> weak_factory_{this};
};

GURL SiteFor(Call& call) {
  GURL site = SiteOf(call.String("origin"));
  if (!site.is_valid()) {
    call.TakeReply().Error("origin must be an http(s) origin");
  }
  return site;
}

}

bool AutoPipBlockedForSite(HostContentSettingsMap* map, const GURL& site) {
  const auto blocks = FindAutoPipBlocks(map, site);
  return blocks.inherited_sibling || !blocks.origins.empty();
}

void ClearEmbargo(Profile* profile,
                  const GURL& site,
                  ContentSettingsType type) {
  if (permissions::PermissionDecisionAutoBlocker* blocker =
          PermissionDecisionAutoBlockerFactory::GetForProfile(profile)) {
    blocker->RemoveEmbargoAndResetCounts(site, type);
  }
}

bool IsEmbargoed(Profile* profile,
                 const GURL& site,
                 ContentSettingsType type) {
  using permissions::PermissionDecisionAutoBlocker;
  PermissionDecisionAutoBlocker* blocker =
      PermissionDecisionAutoBlocker::IsEnabledForContentSetting(type)
          ? PermissionDecisionAutoBlockerFactory::GetForProfile(profile)
          : nullptr;
  return blocker && blocker->IsEmbargoed(site, type);
}

}

AC_PROFILE_CALL(ac_site_settings_get, ardia::OffTheRecord::kAllow) {
  ardia::StateFor<ardia::SiteSettingsState>(call.profile());
  const GURL site = ardia::SiteFor(call);
  if (!site.is_valid()) {
    return;
  }
  HostContentSettingsMap* map = ardia::MapFor(call.profile());
  const std::string origin = ardia::Serialize(site);
  base::DictValue settings;
  for (const ardia::SettingType& type : ardia::kTypes) {
    if (!ardia::Registered(type.type)) {
      continue;
    }
    const bool blocked =
        type.type == ContentSettingsType::AUTO_PICTURE_IN_PICTURE &&
        ardia::AutoPipBlockedForSite(map, site);
    const ContentSetting value =
        blocked ? CONTENT_SETTING_BLOCK
                : map->GetContentSetting(site, site, type.type);
    const bool is_default =
        !blocked && !ardia::ExceptionOrigins(map, type.type).contains(origin);
    base::DictValue setting = base::DictValue()
                                  .Set("value", ardia::ValueName(value))
                                  .Set("isDefault", is_default);
    if (value == CONTENT_SETTING_ASK &&
        ardia::IsEmbargoed(call.profile(), site, type.type)) {
      setting.Set("autoBlocked", true);
    }
    settings.Set(type.name, std::move(setting));
  }
  call.TakeReply().Send(base::DictValue().Set("settings", std::move(settings)));
}

AC_PROFILE_CALL(ac_site_settings_set, ardia::OffTheRecord::kAllow) {
  ardia::StateFor<ardia::SiteSettingsState>(call.profile());
  const GURL site = ardia::SiteFor(call);
  if (!site.is_valid()) {
    return;
  }
  const ardia::SettingType* type =
      ardia::TypeNamed(call.String("type"));
  if (!type) {
    return call.TakeReply().Error("unknown type");
  }
  const std::optional<ContentSetting> value =
      ardia::ValueNamed(call.String("value"));
  if (!value) {
    return call.TakeReply().Error("unknown value");
  }
  const content_settings::ContentSettingsInfo* info =
      content_settings::ContentSettingsRegistry::GetInstance()->Get(
          type->type);
  if (!info) {
    return call.TakeReply().Error("type not available");
  }
  if (*value != CONTENT_SETTING_DEFAULT && !info->IsSettingValid(*value)) {
    return call.TakeReply().Error("value not valid for type");
  }
  if (!ardia::SetSiteSetting(ardia::MapFor(call.profile()), site, type->type,
                             *value)) {
    return call.TakeReply().Error(
        "the regular profile blocks automatic picture-in-picture for this site");
  }
  if (*value == CONTENT_SETTING_DEFAULT || *value == CONTENT_SETTING_ASK ||
      *value == CONTENT_SETTING_ALLOW) {
    ardia::ClearEmbargo(call.profile(), site, type->type);
  }
  call.TakeReply().Ok();
}

AC_PROFILE_CALL(ac_site_settings_reset, ardia::OffTheRecord::kAllow) {
  ardia::StateFor<ardia::SiteSettingsState>(call.profile());
  const GURL site = ardia::SiteFor(call);
  if (!site.is_valid()) {
    return;
  }
  HostContentSettingsMap* map = ardia::MapFor(call.profile());
  for (const ardia::SettingType& type : ardia::kTypes) {
    if (ardia::Registered(type.type)) {
      ardia::SetSiteSetting(map, site, type.type, CONTENT_SETTING_DEFAULT);
      ardia::ClearEmbargo(call.profile(), site, type.type);
    }
  }
  call.TakeReply().Ok();
}

AC_PROFILE_CALL(ac_site_settings_origins, ardia::OffTheRecord::kAllow) {
  ardia::StateFor<ardia::SiteSettingsState>(call.profile());
  HostContentSettingsMap* map = ardia::MapFor(call.profile());
  std::set<std::string> origins;
  for (const ardia::SettingType& type : ardia::kTypes) {
    origins.merge(ardia::ExceptionOrigins(map, type.type));
  }
  base::ListValue list;
  for (const std::string& origin : origins) {
    list.Append(origin);
  }
  call.TakeReply().Send(base::DictValue().Set("origins", std::move(list)));
}
