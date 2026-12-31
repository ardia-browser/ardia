#include <cstdio>
#include <set>
#include <string>
#include <utility>

#include "chrome/browser/ardia/ac_engine.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/permissions/permission_decision_auto_blocker_factory.h"
#include "components/content_settings/core/browser/content_settings_registry.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "components/permissions/permission_decision_auto_blocker.h"
#include "url/gurl.h"

namespace ardia {
base::DictValue last_change;
void Emit(const char*, Profile*, base::DictValue payload) {
  last_change = std::move(payload);
}
}

void ac_site_settings_origins(ardia::Call& call);
void ac_site_settings_get(ardia::Call& call);
void ac_site_settings_set(ardia::Call& call);
void ac_site_settings_reset(ardia::Call& call);

namespace {

int failures = 0;

void Expect(bool ok, const std::string& scenario, const std::string& what) {
  if (!ok) {
    ++failures;
    std::printf("FAIL %s: %s\n", scenario.c_str(), what.c_str());
  }
}

void RegisterCommonTypes() {
  auto* registry = content_settings::ContentSettingsRegistry::GetInstance();
  registry->Clear();
  for (ContentSettingsType type : {
           ContentSettingsType::COOKIES,
           ContentSettingsType::POPUPS,
           ContentSettingsType::MEDIASTREAM_CAMERA,
           ContentSettingsType::MEDIASTREAM_MIC,
           ContentSettingsType::GEOLOCATION,
           ContentSettingsType::NOTIFICATIONS,
       }) {
    content_settings::ContentSettingsInfo info;
    info.SetValid({CONTENT_SETTING_ALLOW, CONTENT_SETTING_BLOCK, CONTENT_SETTING_ASK});
    registry->Register(type, std::move(info));
  }
}

struct Fixture {
  Profile profile;
  permissions::PermissionDecisionAutoBlocker blocker;
  HostContentSettingsMap* map = nullptr;

  Fixture() {
    RegisterCommonTypes();
    map = HostContentSettingsMapFactory::GetForProfile(&profile);
    PermissionDecisionAutoBlockerFactory::Blockers()[&profile] = &blocker;
  }

  ~Fixture() {
    profile.user_data.clear();
    PermissionDecisionAutoBlockerFactory::Blockers().erase(&profile);
    HostContentSettingsMapFactory::Maps().erase(&profile);
  }
};

ardia::Outcome SetSetting(Profile& profile, const std::string& origin, const std::string& type, const std::string& value) {
  ardia::Outcome outcome;
  ardia::Call call(&profile,
                   base::DictValue().Set("origin", origin).Set("type", type).Set("value", value),
                   &outcome);
  ac_site_settings_set(call);
  return outcome;
}

ardia::Outcome ResetSite(Profile& profile, const std::string& origin) {
  ardia::Outcome outcome;
  ardia::Call call(&profile, base::DictValue().Set("origin", origin), &outcome);
  ac_site_settings_reset(call);
  return outcome;
}

std::string AutoBlocked(Profile& profile, const std::string& origin) {
  ardia::Outcome outcome;
  ardia::Call call(&profile, base::DictValue().Set("origin", origin), &outcome);
  ac_site_settings_get(call);
  std::string blocked;
  const base::DictValue* settings = outcome.ok ? outcome.result.FindDict("settings") : nullptr;
  if (!settings) return "no answer";
  for (const char* name : {"popups", "camera", "microphone", "location", "notifications"}) {
    const base::DictValue* setting = settings->FindDict(name);
    if (!setting || !setting->FindString("value")) return std::string("no ") + name;
    if (setting->FindBool("autoBlocked") == true) blocked += std::string(name) + "=" + *setting->FindString("value") + " ";
  }
  return blocked;
}

bool Cleared(const permissions::PermissionDecisionAutoBlocker::Entry& entry) {
  return !entry.embargoed && entry.ignore_count == 0 && entry.dismiss_count == 0;
}

void ResetClearsEmbargoAndCountsForAllRegisteredTypes() {
  const std::string scenario = "reset clears embargo and counts";
  Fixture f;
  const GURL meet("https://meet.google.com/");
  const GURL other("https://example.com/");
  f.map->SetContentSettingDefaultScope(meet, meet, ContentSettingsType::MEDIASTREAM_MIC, CONTENT_SETTING_BLOCK);
  f.blocker.Seed(meet, ContentSettingsType::MEDIASTREAM_MIC, true, 4, 2);
  f.blocker.Seed(meet, ContentSettingsType::MEDIASTREAM_CAMERA, true, 3, 1);
  f.blocker.Seed(meet, ContentSettingsType::GEOLOCATION, true, 4, 0);
  f.blocker.Seed(meet, ContentSettingsType::NOTIFICATIONS, false, 1, 3);
  f.blocker.Seed(other, ContentSettingsType::MEDIASTREAM_MIC, true, 4, 2);

  const ardia::Outcome out = ResetSite(f.profile, "https://meet.google.com");
  Expect(out.ok, scenario, "reset succeeds");
  for (ContentSettingsType type : {
           ContentSettingsType::MEDIASTREAM_MIC,
           ContentSettingsType::MEDIASTREAM_CAMERA,
           ContentSettingsType::GEOLOCATION,
           ContentSettingsType::NOTIFICATIONS,
       }) {
    Expect(Cleared(f.blocker.Get(meet, type)), scenario, "target type embargo and counts cleared");
  }
  Expect(f.map->GetSettingsForOneType(ContentSettingsType::MEDIASTREAM_MIC).empty(), scenario, "mic exception cleared");
  const auto kept = f.blocker.Get(other, ContentSettingsType::MEDIASTREAM_MIC);
  Expect(kept.embargoed && kept.ignore_count == 4 && kept.dismiss_count == 2, scenario, "other origin untouched");
}

void SetDefaultAskAllowClearOnlyTargetEmbargo() {
  for (const char* value : {"default", "ask", "allow"}) {
    const std::string scenario = std::string("set ") + value + " clears target embargo";
    Fixture f;
    const GURL meet("https://meet.google.com/");
    const GURL other("https://example.com/");
    f.blocker.Seed(meet, ContentSettingsType::MEDIASTREAM_MIC, true, 4, 2);
    f.blocker.Seed(meet, ContentSettingsType::MEDIASTREAM_CAMERA, true, 2, 1);
    f.blocker.Seed(other, ContentSettingsType::MEDIASTREAM_MIC, true, 4, 1);

    const ardia::Outcome out = SetSetting(f.profile, "https://meet.google.com", "microphone", value);
    Expect(out.ok, scenario, "set succeeds");
    Expect(Cleared(f.blocker.Get(meet, ContentSettingsType::MEDIASTREAM_MIC)), scenario, "target cleared");
    const auto camera = f.blocker.Get(meet, ContentSettingsType::MEDIASTREAM_CAMERA);
    Expect(camera.embargoed && camera.ignore_count == 2 && camera.dismiss_count == 1, scenario, "other type untouched");
    const auto kept = f.blocker.Get(other, ContentSettingsType::MEDIASTREAM_MIC);
    Expect(kept.embargoed && kept.ignore_count == 4 && kept.dismiss_count == 1, scenario, "other origin untouched");
  }
}

void SetBlockAndErrorsKeepEmbargo() {
  const std::string scenario = "block and errors preserve embargo";
  Fixture f;
  const GURL meet("https://meet.google.com/");
  f.blocker.Seed(meet, ContentSettingsType::MEDIASTREAM_MIC, true, 4, 2);

  Expect(!SetSetting(f.profile, "https://meet.google.com", "microphone", "bogus").ok, scenario, "bogus value fails");
  Expect(!SetSetting(f.profile, "https://meet.google.com", "unknown", "allow").ok, scenario, "unknown type fails");
  Expect(!SetSetting(f.profile, "https://meet.google.com", "sensors", "allow").ok, scenario, "unregistered type fails");
  Expect(f.blocker.Get(meet, ContentSettingsType::MEDIASTREAM_MIC).embargoed, scenario, "errors keep embargo");

  Expect(SetSetting(f.profile, "https://meet.google.com", "microphone", "block").ok, scenario, "block succeeds");
  const auto blocked = f.blocker.Get(meet, ContentSettingsType::MEDIASTREAM_MIC);
  Expect(blocked.embargoed && blocked.ignore_count == 4 && blocked.dismiss_count == 2, scenario, "block keeps embargo");
}

void GetTellsWhatChromiumBlocksByItself() {
  const std::string scenario = "get names automatic blocks";
  const std::string origin = "https://meet.google.com";
  const GURL meet("https://meet.google.com/");
  const auto mic = ContentSettingsType::MEDIASTREAM_MIC;
  Fixture f;
  Expect(AutoBlocked(f.profile, origin).empty(), scenario, "nothing is blocked at first");
  f.blocker.Seed(meet, mic, false, 3, 2);
  Expect(AutoBlocked(f.profile, origin).empty(), scenario, "a few unanswered questions block nothing yet");
  f.blocker.Seed(meet, mic, true, 4, 0);
  f.blocker.Seed(meet, ContentSettingsType::GEOLOCATION, true, 0, 3);
  f.blocker.Seed(meet, ContentSettingsType::POPUPS, true, 4, 0);
  Expect(AutoBlocked(f.profile, origin) == "microphone=ask location=ask ", scenario,
         "it names the blocked ones and keeps the saved value, got " + AutoBlocked(f.profile, origin));
  Expect(AutoBlocked(f.profile, "https://example.com").empty(), scenario, "another site isn't blocked");
  for (const ContentSetting saved : {CONTENT_SETTING_ALLOW, CONTENT_SETTING_BLOCK}) {
    f.map->SetContentSettingDefaultScope(meet, meet, mic, saved);
    Expect(AutoBlocked(f.profile, origin) == "location=ask ", scenario, "a saved answer counts more than the automatic block");
  }
  Expect(SetSetting(f.profile, origin, "microphone", "ask").ok, scenario, "set ask succeeds");
  Expect(AutoBlocked(f.profile, origin) == "location=ask ", scenario, "choosing Ask ends the block");
  Expect(ResetSite(f.profile, origin).ok && AutoBlocked(f.profile, origin).empty(), scenario, "a reset ends every block");
}

bool Matches(Profile& profile, const std::string& origin, const char* kind, const char* value, bool is_default) {
  ardia::Outcome outcome;
  ardia::Call call(&profile, base::DictValue().Set("origin", origin), &outcome);
  ac_site_settings_get(call);
  const auto* settings = outcome.result.FindDict("settings");
  const auto* setting = settings ? settings->FindDict(kind) : nullptr;
  return setting && setting->FindBool("isDefault") == is_default && setting->FindString("value") &&
         *setting->FindString("value") == value;
}

std::set<std::string> Origins(Profile& profile) {
  ardia::Outcome outcome;
  ardia::Call call(&profile, base::DictValue(), &outcome);
  ac_site_settings_origins(call);
  std::set<std::string> result;
  if (const auto* origins = outcome.result.FindList("origins")) {
    for (size_t i = 0; i < origins->size(); ++i) result.insert((*origins)[i].GetString());
  }
  return result;
}

void ThirdPartyCookiesOnlyOnTheTopLevelOrigin() {
  const std::string scenario = "third-party cookies";
  const std::string top = "https://teams.test";
  const std::string other = "https://other.test";
  const char* kind = "thirdPartyCookies";
  Fixture f;
  auto& profile = f.profile;
  Expect(Matches(profile, top, kind, "default", true), scenario, "no exception initially");
  f.map->SetContentSettingCustomScope(ContentSettingsPattern::Wildcard(), ContentSettingsPattern(other),
                                      ContentSettingsType::COOKIES, CONTENT_SETTING_ALLOW);
  Expect(Matches(profile, other, kind, "allow", false), scenario, "recognizes Chromium exception");
  Expect(Origins(profile) == std::set{other}, scenario, "lists secondary origin");
  for (const char* value : {"ask", "block"}) {
    Expect(!SetSetting(profile, top, kind, value).ok, scenario, "rejects unsupported value");
  }
  Expect(SetSetting(profile, top, kind, "allow").ok, scenario, "allow succeeds");
  const auto* changed_type = ardia::last_change.FindString("type");
  const auto* changed_origin = ardia::last_change.FindString("origin");
  Expect(changed_type && *changed_type == kind && changed_origin && *changed_origin == top,
         scenario, "change reports the top-level origin and setting");
  const auto& rules = f.map->cookie_rules;
  Expect(rules.size() == 2 && rules.back().primary_pattern == ContentSettingsPattern::Wildcard() &&
             rules.back().secondary_pattern == ContentSettingsPattern(top + ":443") && rules.back().setting == CONTENT_SETTING_ALLOW,
         scenario, "uses exact secondary scope");
  Expect(Matches(profile, top, kind, "allow", false), scenario, "allow reads back");
  Expect(Matches(profile, "https://sub.teams.test", kind, "default", true), scenario, "no subdomain exception");
  Expect(Matches(profile, top, "cookies", "block", true), scenario, "ordinary default stays independent");
  Expect(SetSetting(profile, top, "cookies", "block").ok, scenario, "set ordinary permission");
  Expect(SetSetting(profile, top, kind, "default").ok && Matches(profile, top, kind, "default", true),
         scenario, "default removes exception");
  Expect(Matches(profile, top, "cookies", "block", false), scenario, "ordinary permission survives");
  Expect(SetSetting(profile, top, kind, "allow").ok && ResetSite(profile, top).ok, scenario, "reset succeeds");
  Expect(Origins(profile) == std::set{other} && rules.size() == 1, scenario, "reset preserves other site");
  Expect(SetSetting(profile, other, kind, "allow").ok && Origins(profile) == std::set{other},
         scenario, "exact and portless patterns list one origin");
  Expect(ResetSite(profile, other).ok && rules.empty() && Origins(profile).empty(), scenario, "reset Chromium exception");
}

void ThirdPartyCookiesKeepEachPortApart() {
  const std::string scenario = "third-party cookie ports";
  const std::string plain = "https://teams.test";
  const std::string custom = "https://teams.test:8443";
  const char* kind = "thirdPartyCookies";
  for (const bool on_custom : {false, true}) {
    const std::string& chosen = on_custom ? custom : plain;
    const std::string& other = on_custom ? plain : custom;
    Fixture f;
    const auto& rules = f.map->cookie_rules;
    Expect(SetSetting(f.profile, chosen, kind, "allow").ok, scenario, "allow succeeds");
    Expect(rules.size() == 1 && rules.back().secondary_pattern == ContentSettingsPattern(on_custom ? custom : plain + ":443"),
           scenario, "saves the exact port");
    Expect(Matches(f.profile, chosen, kind, "allow", false) && Matches(f.profile, other, kind, "default", true),
           scenario, "the other port has no exception");
    Expect(Origins(f.profile) == std::set{chosen}, scenario, "lists the origin with its port");
    Expect(SetSetting(f.profile, other, kind, "allow").ok && Origins(f.profile) == std::set{chosen, other},
           scenario, "both ports are listed");
    Expect(ResetSite(f.profile, other).ok && Origins(f.profile) == std::set{chosen}, scenario, "a reset keeps the other port");
    Expect(SetSetting(f.profile, chosen, kind, "default").ok && rules.empty(), scenario, "default removes the last exception");
  }
}

void OnlyUserTopLevelAllowsCanBeReset() {
  const std::string scenario = "cookie rule scope";
  const std::string top = "https://teams.test";
  for (bool wildcard : {false, true}) {
    for (bool pref : {false, true}) {
      for (bool expired : {false, true}) {
        for (bool incognito : {false, true}) {
          for (auto value : {CONTENT_SETTING_ALLOW, CONTENT_SETTING_BLOCK, CONTENT_SETTING_SESSION_ONLY}) {
            Fixture f;
            using content_settings::mojom::ProviderType;
            f.map->cookie_rules.push_back({
                .primary_pattern = ContentSettingsPattern(wildcard ? "*" : "https://embed.test"),
                .secondary_pattern = ContentSettingsPattern(top),
                .source = pref ? ProviderType::kPrefProvider : ProviderType::kDefaultProvider,
                .incognito = incognito,
                .expired = expired,
                .setting = value,
            });
            const bool allowed = wildcard && pref && !expired && !incognito && value == CONTENT_SETTING_ALLOW;
            Expect(Matches(f.profile, top, "thirdPartyCookies", allowed ? "allow" : "default", !allowed),
                   scenario, "only a live user allow appears");
            Expect(Origins(f.profile).contains(top) == allowed, scenario, "listing agrees");
            Expect(ResetSite(f.profile, top).ok && f.map->cookie_rules.empty() == allowed,
                   scenario, "reset only removes the listed exception");
          }
        }
      }
    }
  }
}

void NullAutoBlockerDoesNotCrash() {
  const std::string scenario = "null auto blocker";
  Fixture f;
  PermissionDecisionAutoBlockerFactory::Blockers().erase(&f.profile);
  Expect(SetSetting(f.profile, "https://meet.google.com", "microphone", "allow").ok, scenario, "set succeeds");
  Expect(ResetSite(f.profile, "https://meet.google.com").ok, scenario, "reset succeeds");
  Expect(AutoBlocked(f.profile, "https://meet.google.com").empty(), scenario, "get answers");
}

}

int main() {
  ThirdPartyCookiesOnlyOnTheTopLevelOrigin();
  ThirdPartyCookiesKeepEachPortApart();
  OnlyUserTopLevelAllowsCanBeReset();
  ResetClearsEmbargoAndCountsForAllRegisteredTypes();
  SetDefaultAskAllowClearOnlyTargetEmbargo();
  SetBlockAndErrorsKeepEmbargo();
  GetTellsWhatChromiumBlocksByItself();
  NullAutoBlockerDoesNotCrash();
  if (failures != 0) {
    std::printf("%d failures\n", failures);
    return 1;
  }
  std::printf("site settings embargo scenarios passed\n");
  return 0;
}
