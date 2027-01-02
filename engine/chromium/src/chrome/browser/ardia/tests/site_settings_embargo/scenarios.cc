#include <cstdio>
#include <string>
#include <utility>

#include "ardia/core/ac_content_hooks.h"
#include "chrome/browser/ardia/ac_auto_pip.h"
#include "chrome/browser/ardia/ac_engine.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/common/frame/user_activation_state.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/permissions/permission_decision_auto_blocker_factory.h"
#include "components/content_settings/core/browser/content_settings_registry.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "components/permissions/permission_decision_auto_blocker.h"
#include "url/gurl.h"

namespace ardia {
void Emit(const char*, Profile*, base::DictValue) {}
}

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
           ContentSettingsType::AUTO_PICTURE_IN_PICTURE,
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

bool Blocked(Profile& profile, const std::string& url, const char* type) {
  ardia::Outcome out;
  ardia::Call call(&profile, base::DictValue().Set("origin", url), &out);
  ac_site_settings_get(call);
  const auto* setting = out.result.FindDict("settings")->FindDict(type);
  return setting->FindBool("isDefault") == false && *setting->FindString("value") == "block";
}

void AutoPipUsesTheTopLevelSite() {
  const char* pip = "autoPictureInPicture";
  const char* first = "https://www.youtube.com/watch?v=one";
  const char* second = "https://m.youtube.com/watch?v=two";
  Fixture f;
  Fixture other;
  const GURL old(first);
  f.map->SetContentSettingDefaultScope(old, old, ContentSettingsType::AUTO_PICTURE_IN_PICTURE,
                                       CONTENT_SETTING_BLOCK);
  SetSetting(f.profile, first, "camera", "block");
  for (const char* url : {"https://www.youtube.com/watch?v=two", "https://youtube.com/", second,
                          "http://music.youtube.com:8080/"}) {
    Expect(Blocked(f.profile, url, pip), "saved PiP block", url);
  }
  for (const char* url : {"https://notyoutube.com", "https://youtube.com.example.org", "https://youtu.be"}) {
    Expect(!Blocked(f.profile, url, pip), "different site", url);
  }
  Expect(!Blocked(other.profile, first, pip), "PiP", "other profile");
  Expect(!Blocked(f.profile, second, "camera"), "PiP", "camera stays origin scoped");
  SetSetting(f.profile, second, pip, "default");
  Expect(!Blocked(f.profile, first, pip), "PiP", "re-enable from sibling");
  const GURL allowed("https://music.youtube.com");
  SetSetting(f.profile, allowed.spec(), pip, "allow");
  SetSetting(f.profile, first, pip, "block");
  Expect(Blocked(f.profile, allowed.spec(), pip), "PiP", "block overrides a saved sibling allow");
  SetSetting(f.profile, second, pip, "block");
  SetSetting(f.profile, "https://elsewhere.com", pip, "block");
  ResetSite(f.profile, "https://youtube.com");
  Expect(!Blocked(f.profile, first, pip) && !Blocked(f.profile, second, pip), "PiP", "reset all blocks");
  Expect(f.map->GetContentSetting(allowed, allowed, ContentSettingsType::AUTO_PICTURE_IN_PICTURE) ==
             CONTENT_SETTING_ALLOW, "PiP", "preserve sibling allow");
  Expect(Blocked(f.profile, first, "camera"), "PiP", "keep camera block");
  Expect(Blocked(f.profile, "https://elsewhere.com", pip), "PiP", "keep unrelated block");
  SetSetting(f.profile, "http://127.0.0.1", pip, "block");
  Expect(Blocked(f.profile, "https://127.0.0.1", pip), "PiP", "exact IP across schemes");
  Expect(!Blocked(f.profile, "http://127.0.0.2", pip), "PiP", "different IP");
  for (const char* suffix : {"co.uk", "github.io"}) {
    SetSetting(f.profile, std::string("https://a.one.") + suffix, pip, "block");
    Expect(Blocked(f.profile, std::string("https://b.one.") + suffix, pip), "shared domain", suffix);
    Expect(!Blocked(f.profile, std::string("https://two.") + suffix, pip), "isolated tenants", suffix);
  }
}

void PrivateAutoPipCannotClearAnInheritedSiblingBlock() {
  const char* pip = "autoPictureInPicture";
  const char* root = "https://youtube.com";
  const char* video = "https://www.youtube.com/watch?v=one";
  const char* mobile = "https://m.youtube.com";
  Fixture regular;
  Fixture incognito;
  incognito.map->parent_ = regular.map;
  SetSetting(regular.profile, root, pip, "block");
  SetSetting(incognito.profile, mobile, pip, "block");
  const auto entries = incognito.map->values_;
  for (const char* value : {"allow", "ask"}) {
    const auto result = SetSetting(incognito.profile, video, pip, value);
    Expect(!result.ok && result.error.find("regular profile") != std::string::npos,
           "private PiP", "report the inherited block");
    Expect(incognito.map->values_ == entries, "private PiP", "no partial changes");
  }
  Expect(Blocked(incognito.profile, video, pip) && Blocked(regular.profile, video, pip),
         "private PiP", "both profiles still blocked");
  content::RenderFrameHost frame;
  content::WebContents page{&incognito.profile, GURL(video), &frame, content::Visibility::HIDDEN};
  Expect(ardia::BlockHiddenPictureInPicture(&page), "private PiP", "entry agrees with readback");
  Expect(SetSetting(incognito.profile, "https://example.com", pip, "allow").ok,
         "private PiP", "unrelated site unaffected");
  ResetSite(regular.profile, root);
  Expect(Blocked(incognito.profile, video, pip), "private PiP", "private block survived refusal");
  Expect(SetSetting(incognito.profile, video, pip, "allow").ok &&
             !Blocked(incognito.profile, video, pip) && !ardia::BlockHiddenPictureInPicture(&page),
         "private PiP", "allow works after the inherited block is removed");
  SetSetting(regular.profile, root, pip, "block");
  Expect(ResetSite(incognito.profile, video).ok && Blocked(incognito.profile, video, pip) &&
             Blocked(regular.profile, root, pip),
         "private PiP", "reset inherits the regular block");
  Expect(SetSetting(incognito.profile, root, pip, "allow").ok && !Blocked(incognito.profile, root, pip) &&
             Blocked(regular.profile, root, pip),
         "private PiP", "exact override stays private");
}

void PrivateAutoPipEditsPreserveSiblingOverrides() {
  const char* pip = "autoPictureInPicture";
  const GURL root("https://youtube.com");
  const char* mobile = "https://m.youtube.com";
  const char* video = "https://www.youtube.com";
  const auto type = ContentSettingsType::AUTO_PICTURE_IN_PICTURE;
  for (const std::string override_value : {"allow", "ask"}) {
    const auto expected = override_value == "allow" ? CONTENT_SETTING_ALLOW : CONTENT_SETTING_ASK;
    for (const std::string action : {"reset", "default", "allow", "ask"}) {
      for (bool sibling_block : {false, true}) {
        Fixture regular;
        Fixture incognito;
        incognito.map->parent_ = regular.map;
        const std::string scenario = "private PiP " + action + " preserves " + override_value +
                                     (sibling_block ? " with sibling block" : " without sibling block");
        SetSetting(regular.profile, root.spec(), pip, "block");
        Expect(SetSetting(incognito.profile, root.spec(), pip, override_value).ok, scenario, "override");
        if (sibling_block) SetSetting(incognito.profile, video, pip, "block");
        Expect(Blocked(incognito.profile, video, pip) == sibling_block, scenario, "initial block state");
        const auto result = action == "reset" ? ResetSite(incognito.profile, mobile)
                                              : SetSetting(incognito.profile, mobile, pip, action);
        Expect(result.ok, scenario, "sibling edit succeeds");
        Expect(incognito.map->GetContentSetting(root, root, type) == expected, scenario, "override retained");
        Expect(!Blocked(incognito.profile, video, pip), scenario, "no remaining effective block");
        Expect(Blocked(regular.profile, root.spec(), pip), scenario, "regular block unchanged");
        ResetSite(incognito.profile, root.spec());
        Expect(Blocked(incognito.profile, video, pip), scenario, "reset of the override restores inheritance");
      }
    }
  }
}

void HiddenPageRequestsRespectTheBlock() {
  using content::Visibility;
  Fixture f;
  content::RenderFrameHost original, other;
  const char* url = "https://www.youtube.com/watch?v=one";
  for (const int mode : {0, 1, 2, 3}) {
    const bool blocked = mode & 1;
    g_ardia_auto_picture_in_picture_off = mode & 2;
    SetSetting(f.profile, url, "autoPictureInPicture", blocked ? "block" : "default");
    for (const char* target : {url, "https://m.youtube.com/shorts/two", "https://unrelated.com"}) {
      const bool same_site = GURL(target).host() != "unrelated.com";
      Expect(ardia::AutoPipBlockedForSite(f.map, GURL(target)) == (blocked && same_site),
             "automatic entry", target);
      for (auto visibility : {Visibility::HIDDEN, Visibility::VISIBLE, Visibility::OCCLUDED}) {
        for (const bool requested : {false, true}) {
          for (const bool expired : {false, true}) {
            for (const int changed : {0, 1, 2}) {
              content::WebContents tab{&f.profile, GURL(target), &original, visibility};
              if (requested) ardia::NotePictureInPictureRequest(&tab);
              if (expired) base::TimeTicks::Advance(blink::kActivationLifespan);
              if (changed == 1) tab.frame = &other;
              if (changed == 2) original.CommitNewDocument();
              const bool deny = visibility != Visibility::VISIBLE &&
                                (g_ardia_auto_picture_in_picture_off || (blocked && same_site));
              const bool manual = requested && !expired && changed == 0;
              Expect(ardia::ShouldBlockHiddenPictureInPicture(&tab) == (deny && !manual), "peek", target);
              Expect(ardia::ShouldBlockHiddenPictureInPicture(&tab) == (deny && !manual), "peek keeps allowance", target);
              Expect(ardia::BlockHiddenPictureInPicture(&tab) == (deny && !manual), "entry", target);
              Expect(ardia::ShouldBlockHiddenPictureInPicture(&tab) == deny, "peek after consume", target);
              Expect(ardia::BlockHiddenPictureInPicture(&tab) == deny, "one use", target);
              base::TimeTicks::Advance(blink::kActivationLifespan);
            }
          }
        }
      }
    }
  }
  g_ardia_auto_picture_in_picture_off = false;

  Expect(!ardia::AutoPipBlockedForSite(nullptr, GURL(url)), "null map", "auto pip");
  ardia::NotePictureInPictureRequest(nullptr);
  Expect(!ardia::ShouldBlockHiddenPictureInPicture(nullptr), "null contents", "peek");
  Expect(!ardia::BlockHiddenPictureInPicture(nullptr), "null contents", "block");
  content::WebContents empty{nullptr, GURL(url), nullptr, Visibility::HIDDEN};
  ardia::NotePictureInPictureRequest(&empty);
  Expect(!ardia::ShouldBlockHiddenPictureInPicture(&empty), "null context and frame", "peek");
  Expect(!ardia::BlockHiddenPictureInPicture(&empty), "null context and frame", "block");

  const GURL file_url("file:///tmp/video.html");
  f.map->direct_values_[{file_url.spec(), ContentSettingsType::AUTO_PICTURE_IN_PICTURE}] =
      CONTENT_SETTING_BLOCK;
  Expect(!ardia::AutoPipBlockedForSite(f.map, file_url), "direct block", "not a pref rule");
  content::WebContents file_hidden{&f.profile, file_url, &original, Visibility::HIDDEN};
  Expect(ardia::ShouldBlockHiddenPictureInPicture(&file_hidden), "direct block", "hidden peek blocked");
  Expect(ardia::BlockHiddenPictureInPicture(&file_hidden), "direct block", "hidden blocked");
  content::WebContents file_visible{&f.profile, file_url, &original, Visibility::VISIBLE};
  Expect(!ardia::BlockHiddenPictureInPicture(&file_visible), "direct block", "visible allowed");
  ardia::NotePictureInPictureRequest(&file_hidden);
  Expect(!ardia::ShouldBlockHiddenPictureInPicture(&file_hidden), "direct block", "manual peek");
  Expect(!ardia::BlockHiddenPictureInPicture(&file_hidden), "direct block", "manual once");
  Expect(ardia::BlockHiddenPictureInPicture(&file_hidden), "direct block", "manual consumed");

  SetSetting(f.profile, url, "autoPictureInPicture", "block");
  content::WebContents tab{&f.profile, GURL(url), &original, Visibility::VISIBLE};
  ardia::NotePictureInPictureRequest(&tab);
  Expect(!ardia::BlockHiddenPictureInPicture(&tab), "visible consume", "visible allowed");
  tab.visibility = Visibility::HIDDEN;
  Expect(ardia::BlockHiddenPictureInPicture(&tab), "visible consume", "hidden blocked after consume");
  SetSetting(f.profile, url, "autoPictureInPicture", "default");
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

void OneSiteCanTurnOffJavaScriptOptimization() {
  const std::string scenario = "optimization off for one site";
  const std::string origin = "https://meet.google.com";
  const auto optimizer = ContentSettingsType::JAVASCRIPT_OPTIMIZER;
  Fixture f;
  content_settings::ContentSettingsInfo info;
  info.SetValid({CONTENT_SETTING_ALLOW, CONTENT_SETTING_BLOCK});
  content_settings::ContentSettingsRegistry::GetInstance()->Register(optimizer, std::move(info));
  Expect(SetSetting(f.profile, origin, "javascriptOptimizer", "block").ok, scenario, "block succeeds");
  const auto rules = f.map->GetSettingsForOneType(optimizer);
  Expect(rules.size() == 1, scenario, "only that site has a rule");
  Expect(!SetSetting(f.profile, origin, "javascriptOptimizer", "ask").ok, scenario, "there is nothing to ask");
  ardia::Outcome outcome;
  ardia::Call call(&f.profile, base::DictValue().Set("origin", origin), &outcome);
  ac_site_settings_get(call);
  const base::DictValue* settings = outcome.ok ? outcome.result.FindDict("settings") : nullptr;
  const base::DictValue* setting = settings ? settings->FindDict("javascriptOptimizer") : nullptr;
  Expect(setting && *setting->FindString("value") == "block" && setting->FindBool("isDefault") == false, scenario, "get reads it back");
  Expect(ResetSite(f.profile, origin).ok && f.map->GetSettingsForOneType(optimizer).empty(), scenario, "a reset turns it back on");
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
  AutoPipUsesTheTopLevelSite();
  PrivateAutoPipCannotClearAnInheritedSiblingBlock();
  PrivateAutoPipEditsPreserveSiblingOverrides();
  HiddenPageRequestsRespectTheBlock();
  ResetClearsEmbargoAndCountsForAllRegisteredTypes();
  SetDefaultAskAllowClearOnlyTargetEmbargo();
  SetBlockAndErrorsKeepEmbargo();
  GetTellsWhatChromiumBlocksByItself();
  OneSiteCanTurnOffJavaScriptOptimization();
  NullAutoBlockerDoesNotCrash();
  if (failures != 0) {
    std::printf("%d failures\n", failures);
    return 1;
  }
  std::printf("site settings embargo scenarios passed\n");
  return 0;
}
