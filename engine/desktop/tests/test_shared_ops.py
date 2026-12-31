import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'src'
DESKTOP = SOURCE / 'ardia' / 'desktop'
TESTS = ROOT / 'tests'


TEST_MAIN = r'''
#include <cassert>
#include <cmath>
#include <limits>
#include <memory>
#include <string>
#include <vector>

#include "ardia/core/ac_hooks.h"
#include "ardia/desktop/ac_desktop_engine_ops.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "ardia/desktop/ac_desktop_host_core.h"
#include "ardia/desktop/ac_desktop_media_policy.h"
#include "ardia/desktop/ac_desktop_tab_calls.h"
#include "ardia/desktop/ac_desktop_tab_observer.h"
#include "ardia/desktop/ac_desktop_window_ops.h"
#include "chrome/browser/ardia/ac_profile_deletion.h"
#include "base/base64.h"
#include "base/functional/bind.h"
#include "base/pickle.h"
#include "base/task/single_thread_task_runner.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/ardia/ac_container_partitions.h"
#include "chrome/browser/ardia/ac_page_commands.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.h"
#include "chrome/browser/resource_coordinator/tab_lifecycle_unit_external.h"
#include "chrome/browser/ui/browser_tabrestore.h"
#include "chrome/browser/ui/exclusive_access/exclusive_access_manager.h"
#include "chrome/browser/ui/tabs/tab_muted_utils.h"
#include "components/autofill/content/browser/content_autofill_client.h"
#include "components/autofill/content/browser/content_autofill_driver.h"
#include "content/public/browser/media_session.h"
#include "content/public/browser/web_contents_observer.h"
#include "extensions/browser/install_prompt_data.h"

#include "ardia/desktop/ac_desktop_pip.h"
#include "content/public/browser/video_picture_in_picture_window_controller.h"

namespace content {
WebContents* pip_handler = nullptr;
WebContents* pip_source = nullptr;
int requested_player = -1;
std::string controlled_player;
void ArdiaControlMediaPlayer(WebContents*, const MediaPlayerId& id, std::optional<double> volume, std::optional<double> rate) {
  controlled_player = std::to_string(id.player_id) + (volume ? " volume " + std::to_string(*volume) : "") + (rate ? " rate " + std::to_string(*rate) : "");
}
bool ArdiaMainFrameHandlesEnterPictureInPicture(WebContents* tab) { return tab == pip_handler; }
std::vector<ArdiaLinuxPictureInPictureCandidate> ArdiaLinuxPictureInPictureCandidates(WebContents* tab) {
  if (tab != pip_source) return {};
  const auto frame = tab->GetPrimaryMainFrame()->GetGlobalId();
  return {{{frame, 1}, false, false}, {{frame, 2}, true, false}, {{frame, 3}, true, true}};
}
bool ArdiaLinuxRequestPictureInPicture(WebContents* tab, const MediaPlayerId& id) {
  assert(tab == pip_source);
  requested_player = id.player_id;
  return true;
}
WebContents::~WebContents() {
  auto list = observers_;
  observers_.clear();
  for (auto* o : list) {
    o->WebContentsDestroyed();
    o->ClearWebContents();
  }
}
}

namespace ardia::desktop {
std::string answered_app_link;
void ResolveDesktopExternalApp(const std::string& id, bool open, bool remember) {
  answered_app_link = id + (open ? " open" : " closed") + (remember ? " always" : "");
}
base::ListValue DesktopExternalLaunchesForTest() { return {}; }
}

namespace {

using namespace ardia::desktop;

std::string MakeState(int version, int selected, const std::vector<std::string>& urls) {
  base::Pickle pickle;
  pickle.WriteInt(version);
  pickle.WriteInt(selected);
  pickle.WriteInt(static_cast<int>(urls.size()));
  for (const auto& u : urls) pickle.WriteString(u);
  return base::Base64Encode(pickle.AsBytes());
}

void TestWindowOps() {
  BrowserProcess process;
  g_browser_process = &process;
  Profile default_profile("/profiles/Default", false);
  Profile work_profile("/profiles/Profile Work", false);
  Profile private_profile("/profiles/Default", true, &default_profile);
  default_profile.otr_child_ = &private_profile;
  process.manager_.AddProfile(&default_profile);
  process.manager_.AddProfile(&work_profile);

  DesktopHostCore core;
  std::vector<std::unique_ptr<Browser>> created_browsers;
  std::vector<std::unique_ptr<DesktopTabObserver>> observers;
  int closed_browsers = 0;
  bool window_open = true;
  bool shutting_down = false;
  Browser existing_browser(&work_profile, 505);

  DesktopWindowOpHooks hooks;
  hooks.core = &core;
  hooks.is_window_open = base::BindRepeating([&](uint64_t) { return window_open; });
  hooks.existing_browser = base::BindRepeating([&](uint64_t win, Profile* p) -> Browser* {
    return (win == 10 && p == &work_profile) ? &existing_browser : nullptr;
  });
  hooks.create_browser = base::BindRepeating([&](uint64_t, Profile* p) -> Browser* {
    auto b = std::make_unique<Browser>(p, 600 + static_cast<int>(created_browsers.size()));
    Browser* raw = b.get();
    created_browsers.push_back(std::move(b));
    return raw;
  });
  hooks.close_browser = base::BindRepeating([&](Browser*) { ++closed_browsers; });
  hooks.attach_tab = base::BindRepeating([&](content::WebContents* wc, std::string key) -> DesktopTabObserver* {
    assert(core.creating_tab() == false);
    auto obs = std::make_unique<DesktopTabObserver>();
    obs->key_ = std::move(key);
    DesktopTabObserver* raw = obs.get();
    DesktopTabObserver::All()[wc] = raw;
    observers.push_back(std::move(obs));
    return raw;
  });
  hooks.is_shutting_down = base::BindRepeating([&]() { return shutting_down; });

  {
    base::DictValue args;
    args.Set("profile", "Work");
    auto res = DispatchDesktopWindowOp("chromeWindowId", args, 10, hooks);
    assert(res && res->is_dict() && res->GetDict().FindInt("id") == 505);
    auto missing = DispatchDesktopWindowOp("chromeWindowId", args, 99, hooks);
    assert(missing && missing->is_dict() && missing->GetDict().FindInt("id") == -1);
    ardia::g_deleting = true;
    auto deleting = DispatchDesktopWindowOp("chromeWindowId", args, 10, hooks);
    assert(deleting && deleting->GetDict().FindInt("id") == -1);
    ardia::g_deleting = false;
  }

  {
    ardia::g_executed_browser_commands.clear();
    ardia::g_command_result = true;
    base::DictValue args;
    args.Set("profile", "Work");
    args.Set("command", IDC_PRINT);
    auto res = DispatchDesktopWindowOp("executeChromeCommand", args, 10, hooks);
    assert(res && res->is_bool() && res->GetBool());
    assert(ardia::g_executed_browser_commands == std::vector<int>{IDC_PRINT});
    auto miss = DispatchDesktopWindowOp("executeChromeCommand", args, 99, hooks);
    assert(miss && miss->is_bool() && !miss->GetBool());
    shutting_down = true;
    auto during_shutdown = DispatchDesktopWindowOp("executeChromeCommand", args, 10, hooks);
    assert(during_shutdown && during_shutdown->is_bool() && !during_shutdown->GetBool());
    assert(ardia::g_executed_browser_commands == std::vector<int>{IDC_PRINT});
    shutting_down = false;
  }

  {
    base::DictValue bad;
    bad.Set("key", "t-bad");
    bad.Set("profile", "");
    bad.Set("state", "not-valid-base64!!!");
    auto res = DispatchDesktopWindowOp("restoreTab", bad, 10, hooks);
    assert(res && res->is_dict() && res->GetDict().Find("tab")->is_none());

    base::DictValue wrong_ver;
    wrong_ver.Set("key", "t-ver");
    wrong_ver.Set("profile", "");
    wrong_ver.Set("state", MakeState(2, 0, {"https://a.test"}));
    auto res_ver = DispatchDesktopWindowOp("restoreTab", wrong_ver, 10, hooks);
    assert(res_ver && res_ver->is_dict() && res_ver->GetDict().Find("tab")->is_none());

    base::DictValue ok;
    ok.Set("key", "t-restored");
    ok.Set("profile", "Work");
    ok.Set("foreground", true);
    ok.Set("state", MakeState(1, 99, {"https://one.test", "https://two.test"}));
    auto res_ok = DispatchDesktopWindowOp("restoreTab", ok, 10, hooks);
    assert(res_ok && res_ok->is_dict() && res_ok->GetDict().FindInt("tab").has_value());
    assert(chrome::g_add_restored_tab_calls == 1);
    assert(chrome::g_add_restored_tab_selected == 1);
    assert(chrome::g_add_restored_tab_foreground == true);
    assert(core.FindTab("t-restored") != nullptr);
    assert(DesktopTabObserver::FromWebContents(core.FindTab("t-restored"))->profile_name() == "Work");
  }

  {
    base::DictValue container_args;
    container_args.Set("key", "t-container");
    container_args.Set("profile", "Work");
    container_args.Set("foreground", true);
    container_args.Set("container", "work-box");
    container_args.Set("state", MakeState(1, 0, {"https://box.test"}));
    ardia::g_container_site_available = true;
    auto res = DispatchDesktopWindowOp("restoreTab", container_args, 10, hooks);
    assert(res && res->is_dict() && res->GetDict().FindInt("tab").has_value());
    content::WebContents* wc = core.FindTab("t-container");
    assert(wc && wc->container_ == "work-box");
    assert(wc->GetController().restored_count == 1);
    assert(wc->GetController().load_if_necessary_calls == 1);
  }

  {
    content::WebContents* source = core.FindTab("t-restored");
    ardia::g_in_requested_partition = true;
    base::DictValue dup;
    dup.Set("key", "t-dup");
    dup.Set("source", "t-restored");
    dup.Set("profile", "Work");
    dup.Set("foreground", false);
    auto res = DispatchDesktopWindowOp("duplicateTab", dup, 10, hooks);
    assert(res && res->is_dict() && res->GetDict().FindInt("tab").has_value());
    content::WebContents* copy = core.FindTab("t-dup");
    assert(copy && copy->cloned_from_ == source);

    base::DictValue wrong_profile;
    wrong_profile.Set("key", "t-dup-bad");
    wrong_profile.Set("source", "t-restored");
    wrong_profile.Set("profile", "");
    auto res_bad = DispatchDesktopWindowOp("duplicateTab", wrong_profile, 10, hooks);
    assert(res_bad && res_bad->is_dict() && res_bad->GetDict().Find("tab")->is_none());

    ardia::g_in_requested_partition = false;
    base::DictValue wrong_container;
    wrong_container.Set("key", "t-dup-part");
    wrong_container.Set("source", "t-restored");
    wrong_container.Set("profile", "Work");
    wrong_container.Set("container", "other");
    auto res_part = DispatchDesktopWindowOp("duplicateTab", wrong_container, 10, hooks);
    assert(res_part && res_part->is_dict() && res_part->GetDict().Find("tab")->is_none());
    ardia::g_in_requested_partition = true;
  }

  {
    window_open = false;
    base::DictValue args;
    args.Set("key", "t-closed-win");
    args.Set("profile", "Work");
    args.Set("state", MakeState(1, 0, {"https://a.test"}));
    auto res = DispatchDesktopWindowOp("restoreTab", args, 10, hooks);
    assert(res && res->is_dict() && res->GetDict().FindString("error") != nullptr);
    window_open = true;
  }

  assert(!DispatchDesktopWindowOp("unknownWindowOp", base::DictValue(), 10, hooks).has_value());
  (void)closed_browsers;
  DesktopTabObserver::All().clear();
  DesktopHostCore::Browsers().clear();
  g_browser_process = nullptr;
}

void TestTabOps() {
  Profile profile("/profiles/Default", false);
  Browser browser(&profile, 10);
  auto wc0 = std::make_unique<content::WebContents>(&profile, 1);
  auto wc1 = std::make_unique<content::WebContents>(&profile, 2);
  content::WebContents* tab0 = wc0.get();
  content::WebContents* tab1 = wc1.get();
  browser.GetTabStripModel()->InsertWebContentsAt(0, std::move(wc0), 1);
  browser.GetTabStripModel()->InsertWebContentsAt(1, std::move(wc1), 0);
  DesktopHostCore::Browsers()[tab0] = &browser;
  DesktopHostCore::Browsers()[tab1] = &browser;

  DesktopTabCallHooks hooks;

  for (const bool terminate : {true, false}) {
    DesktopTabObserver observer;
    DesktopTabObserver::All()[tab0] = &observer;
    base::DictValue args;
    args.Set("terminate", terminate);
    base::Value result;
    DesktopTabCallReply reply = base::BindOnce([&](base::Value v) { result = std::move(v); });
    assert(DispatchDesktopTabCall(tab0, "resolveUnresponsive", args, reply, hooks));
    assert(result.GetDict().FindBool("ok") == true && observer.resolution == terminate);
  }

  for (const bool muted : {true, false, true}) {
    base::DictValue args;
    args.Set("muted", muted);
    base::Value reply_val;
    DesktopTabCallReply reply = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabCall(tab0, "setMuted", args, reply, hooks));
    assert(reply_val.is_dict() && reply_val.GetDict().FindBool("ok") == true);
    assert(tab0->IsAudioMuted() == muted);
    assert(GetTabAudioMutedReason(tab0) == TabMutedReason::kAudioIndicator);
  }
  assert(GetTabAudioMutedReason(tab1) == TabMutedReason::kNone);

  assert(CallDesktopExtensionView(tab0, "focus", true).FindBool("ok") == true);
  assert(tab0->focus_calls_ == 1);
  assert(CallDesktopExtensionView(tab0, "focus", false).FindBool("ok") == true);
  assert(*CallDesktopExtensionView(tab0, "loadUrl", true).FindString("error") == "unsupported");
  assert(tab0->focus_calls_ == 1);

  {
    DevToolsWindow active, background;
    DevToolsWindow::windows = {{tab0, &active}, {tab1, &background}};
    auto close = [&] {
      DesktopTabCallReply reply = base::BindOnce([](base::Value v) {
        assert(v.GetDict().FindBool("ok") == true);
      });
      assert(DispatchDesktopTabOp(tab1, "closeDevTools", base::DictValue(), reply, hooks));
    };
    close();
    DevToolsWindow::windows.erase(tab1);
    close();
    assert(active.closes == 0 && background.closes == 1);
    DevToolsWindow::windows.clear();
  }

  {
    PictureInPictureWindowManager::GetInstance()->active_ = tab1;
    PictureInPictureWindowManager::GetInstance()->exit_calls_ = 0;
    base::Value reply_val;
    DesktopTabCallReply reply = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab0, "exitPictureInPicture", base::DictValue(), reply, hooks));
    assert(reply_val.is_dict() && reply_val.GetDict().FindBool("ok") == true);
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(PictureInPictureWindowManager::GetInstance()->exit_calls_ == 0);

    DesktopTabCallReply reply2 = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab1, "exitPictureInPicture", base::DictValue(), reply2, hooks));
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(PictureInPictureWindowManager::GetInstance()->exit_calls_ == 1);
  }

  {
    ExclusiveAccessManager manager;
    ExclusiveAccessManager::Managers()[&browser] = &manager;
    base::Value reply_val;
    DesktopTabCallReply reply = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab1, "exitExclusiveAccess", base::DictValue(), reply, hooks));
    assert(reply_val.is_dict() && reply_val.GetDict().FindBool("ok") == true);
    assert(manager.deactivated_ == std::vector<content::WebContents*>{tab1});
    ExclusiveAccessManager::Managers().clear();
  }

  {
    ardia::g_executed_tab_commands.clear();
    ardia::g_command_result = true;
    assert(browser.GetTabStripModel()->active_index() == 0);
    base::DictValue args;
    args.Set("command", IDC_INSTALL_PWA);
    base::Value reply_val;
    DesktopTabCallReply reply = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab1, "executeChromeCommand", args, reply, hooks));
    assert(reply_val.is_bool() && reply_val.GetBool());
    assert(browser.GetTabStripModel()->active_index() == 1);
    assert(ardia::g_executed_tab_commands == std::vector<int>{IDC_INSTALL_PWA});

    base::Value missing_reply;
    DesktopTabCallReply r2 = base::BindOnce([&](base::Value v) { missing_reply = std::move(v); });
    assert(DispatchDesktopTabOp(tab1, "executeChromeCommand", base::DictValue(), r2, hooks));
    assert(missing_reply.is_bool() && !missing_reply.GetBool());
  }

  {
    autofill::ContentAutofillDriver driver;
    autofill::ContentAutofillClient client;
    client.manager_ = &driver.GetAutofillManager();
    autofill::ContentAutofillClient::Clients()[tab0] = &client;
    autofill::ContentAutofillDriver::Drivers()[tab0->GetFocusedFrame()] = &driver;

    TrackDesktopAutofillFocus(tab0);
    base::Value reply_val;
    base::DictValue args;
    args.Set("passwords", false);
    DesktopTabCallReply r1 = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab0, "showAutofillSuggestions", args, r1, hooks));
    assert(reply_val.is_bool() && !reply_val.GetBool());

    driver.GetAutofillManager().NotifyFocus({42, {7}});
    DesktopTabCallReply r2 = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab0, "showAutofillSuggestions", args, r2, hooks));
    assert(reply_val.is_bool() && reply_val.GetBool());
    assert(driver.triggered_field_.id == 42);
    assert(driver.triggered_source_ == autofill::AutofillSuggestionTriggerSource::kFormControlElementClicked);

    args.Set("passwords", true);
    DesktopTabCallReply r3 = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab0, "showAutofillSuggestions", args, r3, hooks));
    assert(reply_val.is_bool() && reply_val.GetBool());
    assert(driver.triggered_source_ == autofill::AutofillSuggestionTriggerSource::kManualFallbackPasswords);

    content::RenderFrameHost child_frame;
    autofill::ContentAutofillDriver child_driver;
    child_driver.frame_token_ = {99};
    child_driver.GetAutofillManager().observers_ = driver.GetAutofillManager().observers_;
    autofill::ContentAutofillDriver::Drivers()[&child_frame] = &child_driver;
    tab0->focused_frame_ = &child_frame;
    driver.GetAutofillManager().NotifyFocus({77, {99}});
    DesktopTabCallReply r4 = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab0, "showAutofillSuggestions", args, r4, hooks));
    assert(reply_val.is_bool() && reply_val.GetBool());
    assert(child_driver.triggered_field_.id == 77);

    child_driver.GetAutofillManager().NotifyStateChanged(
        autofill::AutofillManager::LifecycleState::kActive,
        autofill::AutofillManager::LifecycleState::kPendingReset);
    DesktopTabCallReply r4b = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab0, "showAutofillSuggestions", args, r4b, hooks));
    assert(reply_val.is_bool() && !reply_val.GetBool());

    driver.GetAutofillManager().NotifyFocus({78, {99}});
    driver.GetAutofillManager().NotifyStateChanged(
        autofill::AutofillManager::LifecycleState::kActive,
        autofill::AutofillManager::LifecycleState::kPendingReset);
    DesktopTabCallReply r5 = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
    assert(DispatchDesktopTabOp(tab0, "showAutofillSuggestions", args, r5, hooks));
    assert(reply_val.is_bool() && !reply_val.GetBool());
    tab0->focused_frame_ = &tab0->main_frame_;

    autofill::ContentAutofillClient::Clients().clear();
    autofill::ContentAutofillDriver::Drivers().clear();
  }
  DesktopHostCore::Browsers().clear();
  DesktopTabObserver::All().clear();
}

void TestEngineOpsAndInstallPrompt() {
  BrowserProcess process;
  g_browser_process = &process;
  Profile default_profile("/profiles/Default", false);
  Profile otr_profile("/profiles/Default", true, &default_profile);
  Profile later_profile("/profiles/Profile Later", false);
  process.manager_.AddProfile(&default_profile);

  bool pip_pauses = false;
  DesktopEngineOpHooks hooks;
  hooks.set_pip_close_pauses_video = base::BindRepeating([&](bool v) { pip_pauses = v; });

  {
    base::DictValue args;
    args.Set("enabled", false);
    auto res = DispatchDesktopEngineOp("setAutoPictureInPicture", args, hooks);
    assert(res && res->is_dict() && res->GetDict().FindBool("ok") == true);
    assert(g_ardia_auto_picture_in_picture_off == true);
    assert(HostContentSettingsMapFactory::GetForProfile(&default_profile)->settings_[ContentSettingsType::AUTO_PICTURE_IN_PICTURE] == CONTENT_SETTING_BLOCK);

    process.manager_.AddProfile(&later_profile);
    assert(HostContentSettingsMapFactory::GetForProfile(&later_profile)->settings_[ContentSettingsType::AUTO_PICTURE_IN_PICTURE] == CONTENT_SETTING_BLOCK);

    args.Set("enabled", true);
    DispatchDesktopEngineOp("setAutoPictureInPicture", args, hooks);
    assert(g_ardia_auto_picture_in_picture_off == false);
    assert(HostContentSettingsMapFactory::GetForProfile(&default_profile)->settings_[ContentSettingsType::AUTO_PICTURE_IN_PICTURE] == CONTENT_SETTING_ALLOW);
    assert(HostContentSettingsMapFactory::GetForProfile(&later_profile)->settings_[ContentSettingsType::AUTO_PICTURE_IN_PICTURE] == CONTENT_SETTING_ALLOW);
  }

  {
    base::DictValue answer;
    answer.Set("requestId", "x7");
    answer.Set("open", true);
    answer.Set("remember", true);
    auto taken = DispatchDesktopEngineOp("resolveExternalApp", answer, hooks);
    assert(taken && taken->GetDict().FindBool("ok") == true);
    assert(ardia::desktop::answered_app_link == "x7 open always");
  }
  {
    base::DictValue args;
    args.Set("pauses", true);
    auto res = DispatchDesktopEngineOp("setPictureInPictureClosePausesVideo", args, hooks);
    assert(res && res->is_dict() && res->GetDict().FindBool("ok") == true);
    assert(pip_pauses == true);

    pip_pauses = false;
    DesktopEngineOpHooks empty_hooks;
    assert(!DispatchDesktopEngineOp("setPictureInPictureClosePausesVideo", args, empty_hooks).has_value());
    assert(pip_pauses == false);
  }

  {
    std::vector<base::DictValue> emitted;
    InstallDesktopExtensionInstallPrompt(base::BindRepeating([&](base::DictValue ev) {
      emitted.push_back(std::move(ev));
    }));
    assert(g_ardia_extension_install_prompt != nullptr);

    extensions::Extension ext{"abcdefghijklmnopabcdefghijklmnop", "Test Ext", "1.2.3"};
    extensions::InstallPromptData ext_prompt;
    ext_prompt.extension_ = &ext;
    ext_prompt.type_ = extensions::InstallPromptData::EXTERNAL_INSTALL_PROMPT;
    std::optional<extensions::ExtensionInstallPromptClient::Result> ext_res;
    extensions::ExtensionInstallPromptClient::DoneCallback ext_done =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) { ext_res = p.result; });
    assert(g_ardia_extension_install_prompt(&default_profile, nullptr, ext_prompt, &ext_done));
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(ext_res == extensions::ExtensionInstallPromptClient::Result::ABORTED);
    assert(emitted.empty());

    content::WebContents parent_tab(&default_profile, 30);
    DesktopTabObserver parent_obs;
    parent_obs.key_ = "tab-key-30";
    DesktopTabObserver::All()[&parent_tab] = &parent_obs;

    extensions::InstallPromptData prompt;
    prompt.extension_ = &ext;
    prompt.type_ = extensions::InstallPromptData::INSTALL_PROMPT;
    prompt.permissions_ = {u"Read your data"};
    prompt.icon_.png_bytes = {1, 2, 3, 4};
    std::optional<extensions::ExtensionInstallPromptClient::Result> res1;
    extensions::ExtensionInstallPromptClient::DoneCallback done1 =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) { res1 = p.result; });
    assert(g_ardia_extension_install_prompt(&default_profile, &parent_tab, prompt, &done1));
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(emitted.size() == 1);
    assert(*emitted[0].FindString("event") == "extensionInstallPrompt");
    assert(*emitted[0].FindString("profile") == "");
    assert(*emitted[0].FindString("key") == "tab-key-30");
    const base::DictValue* pdict = emitted[0].FindDict("prompt");
    assert(pdict != nullptr);
    const std::string req1 = *pdict->FindString("requestId");
    assert(*pdict->FindString("id") == ext.id_);
    assert(*pdict->FindString("name") == ext.name_);
    assert(*pdict->FindString("type") == "install");
    assert(pdict->FindString("icon")->starts_with("data:image/png;base64,"));

    base::DictValue resolve_args;
    resolve_args.Set("requestId", req1);
    resolve_args.Set("accepted", true);
    auto r = DispatchDesktopEngineOp("resolveExtensionInstall", resolve_args, hooks);
    assert(r && r->is_dict() && r->GetDict().FindBool("ok") == true);
    assert(res1 == extensions::ExtensionInstallPromptClient::Result::ACCEPTED);

    extensions::InstallPromptData huge_icon_prompt = prompt;
    huge_icon_prompt.icon_.png_bytes.assign(60000, 0xAB);
    content::WebContents otr_tab(&otr_profile, 31);
    DesktopTabObserver otr_obs;
    otr_obs.key_ = "otr-key-31";
    DesktopTabObserver::All()[&otr_tab] = &otr_obs;
    std::optional<extensions::ExtensionInstallPromptClient::Result> res2;
    extensions::ExtensionInstallPromptClient::DoneCallback done2 =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) { res2 = p.result; });
    assert(g_ardia_extension_install_prompt(&otr_profile, &otr_tab, huge_icon_prompt, &done2));
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(emitted.size() == 2);
    assert(emitted[1].FindString("key") == nullptr);
    assert(emitted[1].FindDict("prompt")->FindString("icon")->empty());
    const std::string req2 = *emitted[1].FindDict("prompt")->FindString("requestId");

    base::DictValue reject_args;
    reject_args.Set("requestId", req2);
    reject_args.Set("accepted", false);
    DispatchDesktopEngineOp("resolveExtensionInstall", reject_args, hooks);
    assert(res2 == extensions::ExtensionInstallPromptClient::Result::USER_CANCELED);

    auto dying_tab = std::make_unique<content::WebContents>(&default_profile, 32);
    std::optional<extensions::ExtensionInstallPromptClient::Result> res3;
    extensions::ExtensionInstallPromptClient::DoneCallback done3 =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) { res3 = p.result; });
    assert(g_ardia_extension_install_prompt(&default_profile, dying_tab.get(), prompt, &done3));
    dying_tab.reset();
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(res3 == extensions::ExtensionInstallPromptClient::Result::USER_CANCELED);
    assert(emitted.size() == 2);

    extensions::InstallPromptData huge_perms_prompt = prompt;
    huge_perms_prompt.permissions_.assign(1, std::u16string(70000, u'P'));
    std::optional<extensions::ExtensionInstallPromptClient::Result> res_oversize;
    extensions::ExtensionInstallPromptClient::DoneCallback done_oversize =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) { res_oversize = p.result; });
    assert(g_ardia_extension_install_prompt(&default_profile, &parent_tab, huge_perms_prompt, &done_oversize));
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(res_oversize == extensions::ExtensionInstallPromptClient::Result::ABORTED);
    assert(emitted.size() == 2);

    auto dying_profile = std::make_unique<Profile>("/profiles/Profile Dying", false);
    std::optional<extensions::ExtensionInstallPromptClient::Result> res_prof;
    extensions::ExtensionInstallPromptClient::DoneCallback done_prof =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) { res_prof = p.result; });
    assert(g_ardia_extension_install_prompt(dying_profile.get(), nullptr, prompt, &done_prof));
    dying_profile->NotifyWillBeDestroyed();
    assert(res_prof == extensions::ExtensionInstallPromptClient::Result::ABORTED);
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(emitted.size() == 2);

    auto dying_ext_profile = std::make_unique<Profile>("/profiles/Profile DyingExt", false);
    int ext_done_calls = 0;
    std::optional<extensions::ExtensionInstallPromptClient::Result> res_dying_ext;
    extensions::ExtensionInstallPromptClient::DoneCallback done_dying_ext =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) {
          ++ext_done_calls;
          res_dying_ext = p.result;
        });
    assert(g_ardia_extension_install_prompt(dying_ext_profile.get(), nullptr, ext_prompt, &done_dying_ext));
    dying_ext_profile->NotifyWillBeDestroyed();
    assert(ext_done_calls == 1);
    assert(res_dying_ext == extensions::ExtensionInstallPromptClient::Result::ABORTED);
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(ext_done_calls == 1);

    std::optional<extensions::ExtensionInstallPromptClient::Result> res4;
    extensions::ExtensionInstallPromptClient::DoneCallback done4 =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) { res4 = p.result; });
    assert(g_ardia_extension_install_prompt(&default_profile, &parent_tab, prompt, &done4));
    UninstallDesktopExtensionInstallPrompt();
    assert(g_ardia_extension_install_prompt == nullptr);
    assert(res4 == extensions::ExtensionInstallPromptClient::Result::ABORTED);
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(emitted.size() == 2);

    emitted.clear();
    InstallDesktopExtensionInstallPrompt(base::BindRepeating([&](base::DictValue ev) {
      emitted.push_back(std::move(ev));
    }));

    auto closing_otr_tab = std::make_unique<content::WebContents>(&otr_profile, 33);
    DesktopTabObserver closing_otr_obs;
    closing_otr_obs.key_ = "otr-key-33";
    DesktopTabObserver::All()[closing_otr_tab.get()] = &closing_otr_obs;
    std::optional<extensions::ExtensionInstallPromptClient::Result> res_otr_close;
    extensions::ExtensionInstallPromptClient::DoneCallback done_otr_close =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) {
          res_otr_close = p.result;
        });
    assert(g_ardia_extension_install_prompt(&otr_profile, closing_otr_tab.get(), prompt, &done_otr_close));
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(emitted.size() == 1);
    assert(*emitted[0].FindString("event") == "extensionInstallPrompt");
    assert(emitted[0].FindString("key") == nullptr);
    const std::string otr_req = *emitted[0].FindDict("prompt")->FindString("requestId");
    closing_otr_tab.reset();
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(res_otr_close == extensions::ExtensionInstallPromptClient::Result::USER_CANCELED);
    assert(emitted.size() == 2);
    assert(*emitted[1].FindString("event") == "extensionInstallDismissed");
    assert(*emitted[1].FindString("requestId") == otr_req);

    auto emitted_dying_profile = std::make_unique<Profile>("/profiles/Profile EmittedDying", false);
    std::optional<extensions::ExtensionInstallPromptClient::Result> res_emitted_prof;
    extensions::ExtensionInstallPromptClient::DoneCallback done_emitted_prof =
        base::BindOnce([&](extensions::ExtensionInstallPromptClient::DoneCallbackPayload p) {
          res_emitted_prof = p.result;
        });
    assert(g_ardia_extension_install_prompt(emitted_dying_profile.get(), nullptr, prompt, &done_emitted_prof));
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    assert(emitted.size() == 3);
    const std::string dying_req = *emitted[2].FindDict("prompt")->FindString("requestId");
    emitted_dying_profile->NotifyWillBeDestroyed();
    assert(res_emitted_prof == extensions::ExtensionInstallPromptClient::Result::ABORTED);
    assert(emitted.size() == 4);
    assert(*emitted[3].FindString("event") == "extensionInstallDismissed");
    assert(*emitted[3].FindString("requestId") == dying_req);

    UninstallDesktopExtensionInstallPrompt();
  }

  {
    std::vector<base::DictValue> emitted;
    assert(g_ardia_extension_side_panel == nullptr);
    InstallDesktopExtensionSidePanel(base::BindRepeating([&](base::DictValue ev) {
      emitted.push_back(std::move(ev));
    }));
    const std::string id = "abcdefghijklmnopabcdefghijklmnop";
    content::WebContents shown(&default_profile, 40);
    content::WebContents behind(&default_profile, 41);
    content::WebContents foreign(&default_profile, 42);
    DesktopTabObserver shown_obs;
    shown_obs.key_ = "shown";
    DesktopTabObserver behind_obs;
    behind_obs.key_ = "behind";
    DesktopTabObserver released_obs;
    DesktopTabObserver::All()[&shown] = &shown_obs;
    DesktopTabObserver::All()[&behind] = &behind_obs;
    tabs::TabInterface active(&shown);
    BrowserWindowInterface window;
    window.active_ = &active;
    const auto last = [&](const std::string& key, bool open) {
      const base::DictValue* panel = emitted.back().FindDict("panel");
      return *emitted.back().FindString("event") == "extensionSidePanel" &&
             *emitted.back().FindString("key") == key && *panel->FindString("extensionId") == id &&
             panel->FindBool("open") == open;
    };
    assert(g_ardia_extension_side_panel(&window, nullptr, id, true));
    assert(emitted.size() == 1 && last("shown", true));
    assert(g_ardia_extension_side_panel(&window, &behind, id, true));
    assert(emitted.size() == 2 && last("behind", true));
    assert(g_ardia_extension_side_panel(&window, nullptr, id, false));
    assert(emitted.size() == 3 && last("shown", false));
    assert(g_ardia_extension_side_panel(&window, &foreign, id, true));
    DesktopTabObserver::All()[&foreign] = &released_obs;
    assert(g_ardia_extension_side_panel(&window, &foreign, id, true));
    window.active_ = nullptr;
    assert(g_ardia_extension_side_panel(&window, nullptr, id, true));
    assert(g_ardia_extension_side_panel(nullptr, nullptr, id, true));
    assert(emitted.size() == 3);
    UninstallDesktopExtensionSidePanel();
    assert(g_ardia_extension_side_panel == nullptr);
  }

  assert(!DispatchDesktopEngineOp("unknownEngineOp", base::DictValue(), hooks).has_value());
  DesktopTabObserver::All().clear();
  HostContentSettingsMapFactory::Maps().clear();
  g_browser_process = nullptr;
}

void TestDesktopMediaPolicy() {
  using namespace ardia::desktop_media;

  assert(AllowedArtworkUrl("https://cdn.ardia.test/art.png"));
  assert(AllowedArtworkUrl("http://cdn.ardia.test/art.png"));
  assert(AllowedArtworkUrl("data:image/png;base64,AAAA"));
  assert(!AllowedArtworkUrl(""));
  assert(!AllowedArtworkUrl("javascript:alert(1)"));
  assert(!AllowedArtworkUrl("file:///etc/passwd"));
  assert(!AllowedArtworkUrl("data:text/html,<script>"));
  assert(!AllowedArtworkUrl("https://" + std::string(kMaxArtworkBytes, 'a')));
  assert(AllowedArtworkUrl("https://" + std::string(kMaxArtworkBytes - 8, 'a')));

  assert(PickBestArtworkUrl({
             {"javascript:alert(1)", 999999},
             {"https://a.test/small.png", 64 * 64},
             {"https://a.test/big.png", 512 * 512},
             {"https://a.test/mid.png", 128 * 128},
         }) == "https://a.test/big.png");
  assert(PickBestArtworkUrl({
             {"file:///tmp/a.png", 1000},
             {"https://a.test/first.png", 0},
             {"https://a.test/second.png", 0},
         }) == "https://a.test/first.png");
  assert(PickBestArtworkUrl({
             {"https://a.test/unsized.png", 0},
             {"https://a.test/sized.png", 32 * 32},
         }) == "https://a.test/sized.png");
  assert(!PickBestArtworkUrl({{"javascript:x", 100}, {"file:///x", 200}}));

  assert(TruncateUtf8CodePoints(std::string(1050, 'x')).size() == 1024);
  std::string emojis;
  for (int i = 0; i < 1030; ++i) emojis += "\xF0\x9F\x8E\xB5";
  const std::string clipped_emojis = TruncateUtf8CodePoints(emojis);
  assert(clipped_emojis.size() == 1024 * 4);
  assert(clipped_emojis.substr(clipped_emojis.size() - 4) == "\xF0\x9F\x8E\xB5");
  std::string mixed = std::string(1022, 'a') + "\xC3\xA9" + "\xE4\xB8\xAD" + "\xF0\x9F\x8E\xB5";
  const std::string clipped_mixed = TruncateUtf8CodePoints(mixed);
  assert(clipped_mixed == std::string(1022, 'a') + "\xC3\xA9" + "\xE4\xB8\xAD");
  std::string truncated_tail = "hi\xF0\x9F";
  assert(TruncateUtf8CodePoints(truncated_tail) == "hi");

  assert(MediaSessionActionName(DesktopMediaSessionAction::kPlay) == "play");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kPause) == "pause");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kPreviousTrack) == "previoustrack");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kNextTrack) == "nexttrack");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kSeekBackward) == "seekbackward");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kSeekForward) == "seekforward");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kSkipAd) == "skipad");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kStop) == "stop");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kSeekTo) == "seekto");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kEnterPictureInPicture) == "enterpictureinpicture");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kExitPictureInPicture) == "exitpictureinpicture");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kToggleMicrophone) == "togglemicrophone");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kToggleCamera) == "togglecamera");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kHangUp) == "hangup");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kPreviousSlide) == "previousslide");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kNextSlide) == "nextslide");
  assert(MediaSessionActionName(DesktopMediaSessionAction::kEnterAutoPictureInPicture) == "enterautopictureinpicture");
  assert(!MediaSessionActionName(static_cast<DesktopMediaSessionAction>(999)));

  DesktopMediaSessionSample sample;
  assert(!BuildDesktopNowPlaying(sample));
  sample.active = true;
  sample.playing = true;
  sample.controllable = true;
  sample.has_video = true;
  sample.title = "Song";
  sample.artist = "Artist";
  sample.album = "Album";
  sample.artwork = "https://cdn.ardia.test/cover.jpg";
  sample.position = 12.5;
  sample.duration = 200.0;
  sample.playback_rate = 1.5;
  sample.now_ms = 1700000000000.0;
  sample.actions = {
      DesktopMediaSessionAction::kPlay,
      DesktopMediaSessionAction::kPause,
      DesktopMediaSessionAction::kPlay,
      DesktopMediaSessionAction::kNextTrack,
      static_cast<DesktopMediaSessionAction>(999),
  };
  auto built = BuildDesktopNowPlaying(sample);
  assert(built.has_value());
  assert(built->title == "Song" && built->artist == "Artist" && built->album == "Album");
  assert(built->artwork == "https://cdn.ardia.test/cover.jpg");
  assert(built->playback_state == "playing");
  assert(built->position == 12.5 && built->duration == 200.0 && built->playback_rate == 1.5);
  assert(built->timestamp == 1700000000000.0 && built->has_video && built->controllable);
  assert((built->actions == std::vector<std::string>{"play", "pause", "nexttrack"}));

  DesktopMediaSessionSample clamped = sample;
  clamped.playing = false;
  clamped.position = 999.0;
  clamped.playback_rate = std::numeric_limits<double>::infinity();
  clamped.artwork = "javascript:bad";
  auto built_clamped = BuildDesktopNowPlaying(clamped);
  assert(built_clamped && built_clamped->playback_state == "paused");
  assert(built_clamped->position == 200.0 && built_clamped->playback_rate == 1.0);
  assert(!built_clamped->artwork.has_value());

  DesktopMediaSessionSample negative_pos = sample;
  negative_pos.position = -5.0;
  negative_pos.duration = 0.0;
  auto built_neg = BuildDesktopNowPlaying(negative_pos);
  assert(built_neg && built_neg->position == 0.0 && !built_neg->duration.has_value());

  DesktopMediaSessionSample many = sample;
  many.actions.clear();
  for (int i = 0; i < 100; ++i) {
    many.actions.push_back(static_cast<DesktopMediaSessionAction>(i % 17));
  }
  assert(BuildDesktopNowPlaying(many)->actions.size() <= kMaxActions);
  assert(BuildDesktopNowPlaying(many)->actions.size() == 17);

  assert(SameDesktopNowPlaying(std::nullopt, std::nullopt));
  assert(!SameDesktopNowPlaying(built, std::nullopt));
  assert(!SameDesktopNowPlaying(std::nullopt, built));
  DesktopNowPlaying ticked = *built;
  ticked.timestamp += 2000.0;
  ticked.position += 3.0;
  assert(SameDesktopNowPlaying(built, ticked));
  DesktopNowPlaying sought = ticked;
  sought.position = 100.0;
  assert(!SameDesktopNowPlaying(built, sought));
  DesktopNowPlaying retitled = *built;
  retitled.title = "Other";
  assert(!SameDesktopNowPlaying(built, retitled));
  DesktopNowPlaying paused_before = *built;
  paused_before.playback_state = "paused";
  DesktopNowPlaying paused_later = paused_before;
  paused_later.timestamp += 5000.0;
  assert(SameDesktopNowPlaying(paused_before, paused_later));

  assert(ResolveDesktopMediaCommand("play", 0.0, false)->operation == DesktopMediaCommandOp::kResume);
  assert(ResolveDesktopMediaCommand("pause", std::nullopt, true)->operation == DesktopMediaCommandOp::kSuspend);
  assert(ResolveDesktopMediaCommand("toggle", std::nullopt, true)->operation == DesktopMediaCommandOp::kSuspend);
  assert(ResolveDesktopMediaCommand("toggle", std::nullopt, false)->operation == DesktopMediaCommandOp::kResume);
  assert(ResolveDesktopMediaCommand("next", 0.0, true)->operation == DesktopMediaCommandOp::kNextTrack);
  assert(ResolveDesktopMediaCommand("previous", 0.0, true)->operation == DesktopMediaCommandOp::kPreviousTrack);
  assert(ResolveDesktopMediaCommand("stop", 0.0, true)->operation == DesktopMediaCommandOp::kStop);
  auto seek_by = ResolveDesktopMediaCommand("seekBy", -15.0, true);
  assert(seek_by && seek_by->operation == DesktopMediaCommandOp::kSeek && seek_by->seconds == -15.0);
  auto seek_to = ResolveDesktopMediaCommand("seekTo", 42.5, false);
  assert(seek_to && seek_to->operation == DesktopMediaCommandOp::kSeekTo && seek_to->seconds == 42.5);
  assert(ResolveDesktopMediaCommand("seekTo", 0.0, false)->seconds == 0.0);
  auto rate_cmd = ResolveDesktopMediaCommand("rate", 1.5, true);
  assert(rate_cmd && rate_cmd->operation == DesktopMediaCommandOp::kRate && rate_cmd->seconds == 1.5);
  auto vol_cmd = ResolveDesktopMediaCommand("volume", 0.5, true);
  assert(vol_cmd && vol_cmd->operation == DesktopMediaCommandOp::kVolume && vol_cmd->seconds == 0.5);
  assert(ResolveDesktopMediaCommand("volume", 0.0, true)->seconds == 0.0);
  assert(ResolveDesktopMediaCommand("volume", 1.0, true)->seconds == 1.0);
  assert(!ResolveDesktopMediaCommand("volume", -0.01, true));
  assert(!ResolveDesktopMediaCommand("volume", 1.01, true));
  assert(!ResolveDesktopMediaCommand("volume", std::nullopt, true));
  assert(!ResolveDesktopMediaCommand("volume", std::numeric_limits<double>::quiet_NaN(), true));
  assert(!ResolveDesktopMediaCommand("volume", std::numeric_limits<double>::infinity(), true));
  assert(!ResolveDesktopMediaCommand("seekTo", -1.0, true));
  assert(!ResolveDesktopMediaCommand("seekTo", std::nullopt, true));
  assert(!ResolveDesktopMediaCommand("seekBy", 0.0, true));
  assert(!ResolveDesktopMediaCommand("seekBy", 1e-9, true));
  assert(!ResolveDesktopMediaCommand("seekBy", -1e-9, true));
  assert(!ResolveDesktopMediaCommand("seekBy", std::nullopt, true));
  assert(!ResolveDesktopMediaCommand("seekBy", std::numeric_limits<double>::quiet_NaN(), true));
  assert(!ResolveDesktopMediaCommand("seekBy", std::numeric_limits<double>::infinity(), true));
  assert(!ResolveDesktopMediaCommand("seekBy", 1e12, true));
  assert(!ResolveDesktopMediaCommand("seekTo", 1e12, true));
  assert(!ResolveDesktopMediaCommand("play", std::numeric_limits<double>::quiet_NaN(), true));
  assert(!ResolveDesktopMediaCommand("rate", 0.0, true));
  assert(!ResolveDesktopMediaCommand("rate", 17.0, true));
  assert(!ResolveDesktopMediaCommand("rate", std::numeric_limits<double>::quiet_NaN(), true));
  assert(!ResolveDesktopMediaCommand("unknown", 0.0, true));
}

void TestEnterPipAndMediaCommands() {
  Profile profile("/profiles/Default", false);
  content::WebContents tab(&profile, 50);
  tab.main_frame_.url_ = GURL("https://watch.ardia.test/video");
  DesktopTabObserver obs;
  obs.key_ = "t50";
  DesktopTabObserver::All()[&tab] = &obs;
  content::MediaSession session;
  content::MediaSession::Sessions()[&tab] = &session;
  DesktopTabCallHooks hooks;

  {
    auto enter = [&](bool opened = false) {
      base::Value answer;
      DesktopTabCallReply done = base::BindOnce([&](base::Value v) { answer = std::move(v); });
      assert(DispatchDesktopTabOp(&tab, "enterPip", base::DictValue(), done, hooks));
      assert(answer.GetDict().FindBool("opened") == opened);
      return *answer.GetDict().FindString("route");
    };
    auto* manager = PictureInPictureWindowManager::GetInstance();
    auto* overlay = content::PictureInPictureWindowController::GetOrCreateVideoPictureInPictureController(&tab);
    content::WebContents child(&profile, 51);
    manager->active_ = &child;
    tab.pip_video_ = true;
    assert(enter(true) == "session");
    assert(overlay->window.activations == 0);
    manager->active_ = &tab;
    assert(enter(true) == "session");
    assert(overlay->window.activations == 1);
    tab.pip_video_ = false;
    tab.pip_document_ = true;
    manager->child_ = &child;
    assert(enter(true) == "session");
    assert(child.window_.activations == 1);
    manager->active_ = nullptr;
    manager->child_ = nullptr;
    assert(enter(true) == "session");
    tab.pip_document_ = false;
    manager->active_ = &tab;
    assert(enter(true) == "session");
    manager->active_ = nullptr;

    session.sync_state_ = media_session::mojom::MediaSessionInfo::SessionState::kActive;
    session.sync_av_states_ = {media_session::mojom::MediaAudioVideoState::kAudioOnly};
    assert(enter() == "none");
    assert(session.enter_pip_calls_ == 0);

    session.sync_av_states_ = {media_session::mojom::MediaAudioVideoState::kAudioVideo};
    assert(enter() == "session");
    assert(session.enter_pip_calls_ == 1);

    session.sync_state_ = media_session::mojom::MediaSessionInfo::SessionState::kInactive;
    assert(enter() == "none");
    assert(session.enter_pip_calls_ == 1);

    content::pip_source = &tab;
    content::MediaSession::Sessions().erase(&tab);
    assert(enter() == "element");
    assert(content::requested_player == 2);
    content::MediaSession::Sessions()[&tab] = &session;
    content::requested_player = -1;
    session.sync_state_ = media_session::mojom::MediaSessionInfo::SessionState::kActive;
    assert(enter() == "element");
    assert(content::requested_player == 2);
    assert(session.enter_pip_calls_ == 1);
    content::requested_player = -1;
    content::pip_handler = &tab;
    assert(enter() == "session");
    assert(content::requested_player == -1);
    assert(session.enter_pip_calls_ == 2);
    content::pip_handler = nullptr;
    content::pip_source = nullptr;
    session.sync_state_ = media_session::mojom::MediaSessionInfo::SessionState::kInactive;
  }

  {
    obs.media_active_ = true;
    obs.media_playing_ = true;
    session.sync_state_ = media_session::mojom::MediaSessionInfo::SessionState::kActive;
    session.sync_playback_ = media_session::mojom::MediaPlaybackState::kPlaying;
    session.calls_.clear();
    tab.main_frame_.executed_scripts_.clear();

    RunDesktopMediaCommand(&tab, "toggle", 0.0);
    RunDesktopMediaCommand(&tab, "toggle", 0.0);
    RunDesktopMediaCommand(&tab, "play", 0.0);
    RunDesktopMediaCommand(&tab, "pause", 0.0);
    RunDesktopMediaCommand(&tab, "next", 0.0);
    RunDesktopMediaCommand(&tab, "previous", 0.0);
    RunDesktopMediaCommand(&tab, "seekBy", -15.0);
    RunDesktopMediaCommand(&tab, "seekTo", 30.5);
    RunDesktopMediaCommand(&tab, "seekTo", -5.0);
    RunDesktopMediaCommand(&tab, "seekBy", 0.0);
    RunDesktopMediaCommand(&tab, "seekBy", 1e-9);
    RunDesktopMediaCommand(&tab, "seekBy", std::numeric_limits<double>::quiet_NaN());

    assert(tab.main_frame_.executed_scripts_.empty());
    assert(session.calls_.size() == 8);
    assert(session.calls_[0].first == "suspend");
    assert(session.calls_[1].first == "resume");
    assert(session.calls_[2].first == "resume");
    assert(session.calls_[3].first == "suspend");
    assert(session.calls_[4].first == "next");
    assert(session.calls_[5].first == "previous");
    assert(session.calls_[6].first == "seek" && session.calls_[6].second == -15.0);
    assert(session.calls_[7].first == "seekTo" && session.calls_[7].second == 30.5);

    RunDesktopMediaCommand(&tab, "rate", 1.5);
    assert(tab.main_frame_.executed_scripts_.size() == 1);
    assert(session.calls_.size() == 8);

    RunDesktopMediaCommand(&tab, "rate", 0.0);
    assert(tab.main_frame_.executed_scripts_.size() == 1);

    assert(!TryHandleDesktopMediaCommand(&tab, "volume", 0.4));
    assert(TryHandleDesktopMediaCommand(&tab, "volume", 1.5));
    RunDesktopMediaCommand(&tab, "volume", 0.4);
    assert(tab.main_frame_.executed_scripts_.size() == 2);
    assert(session.calls_.size() == 8);
    RunDesktopMediaCommand(&tab, "volume", -0.1);
    assert(tab.main_frame_.executed_scripts_.size() == 2);

    obs.heard_player_ = content::MediaPlayerId{};
    obs.heard_player_->player_id = 3;
    assert(TryHandleDesktopMediaCommand(&tab, "volume", 0.4));
    assert(content::controlled_player == "3 volume 0.400000");
    assert(TryHandleDesktopMediaCommand(&tab, "rate", 1.5));
    assert(content::controlled_player == "3 rate 1.500000");
    assert(tab.main_frame_.executed_scripts_.size() == 2 && session.calls_.size() == 8);

    RunDesktopMediaCommand(&tab, "stop", 0.0);
    assert(session.calls_.size() == 9 && session.calls_[8].first == "stop");
    assert(obs.media_active_ == true);
    tab.main_frame_.executed_scripts_.clear();
    RunDesktopMediaCommand(&tab, "stop", 0.0);
    assert(session.calls_.size() == 9);
    assert(tab.main_frame_.executed_scripts_.size() == 1);

    session.sync_state_ = media_session::mojom::MediaSessionInfo::SessionState::kInactive;
    session.calls_.clear();
    tab.main_frame_.executed_scripts_.clear();
    RunDesktopMediaCommand(&tab, "play", 0.0);
    RunDesktopMediaCommand(&tab, "seekBy", 15.0);
    RunDesktopMediaCommand(&tab, "next", 0.0);
    RunDesktopMediaCommand(&tab, "previous", 0.0);
    assert(session.calls_.empty());
    assert(tab.main_frame_.executed_scripts_.size() == 2);
  }

  content::MediaSession::Sessions().clear();
  DesktopTabObserver::All().clear();
}

}

std::vector<std::string> g_search_engine_requests;
std::optional<std::string> g_search_engine_error;

namespace ardia::desktop {
std::optional<std::string> SetDesktopDefaultSearchEngine(std::string name, std::string keyword, std::string url) {
  g_search_engine_requests.push_back(name + "|" + keyword + "|" + url);
  return g_search_engine_error;
}
}

base::Value RunTabOp(content::WebContents* contents, std::string_view op, const base::DictValue& args,
                     const DesktopTabCallHooks& hooks) {
  base::Value reply_val;
  DesktopTabCallReply reply = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
  assert(DispatchDesktopTabOp(contents, op, args, reply, hooks));
  return reply_val;
}

base::Value RunTabCall(content::WebContents* contents, std::string_view method, const base::DictValue& args,
                       const DesktopTabCallHooks& hooks) {
  base::Value reply_val;
  DesktopTabCallReply reply = base::BindOnce([&](base::Value v) { reply_val = std::move(v); });
  assert(DispatchDesktopTabCall(contents, method, args, reply, hooks));
  return reply_val;
}

void TestDiscardAndUnloadShareOneOutcome() {
  Profile profile("/profiles/Default", false);
  DesktopTabCallHooks hooks;
  using Unit = resource_coordinator::TabLifecycleUnitExternal;
  for (const bool available : {false, true}) {
    for (const bool accepts : {false, true}) {
      for (const bool already : {false, true}) {
        for (const bool unload : {false, true}) {
          content::WebContents call_tab(&profile, 70);
          content::WebContents op_tab(&profile, 71);
          call_tab.discarded_ = already;
          op_tab.discarded_ = already;
          Unit::available = available;
          Unit::discard = accepts ? +[](content::WebContents* c) { c->discarded_ = true; return true; }
                                  : +[](content::WebContents*) { return false; };
          base::DictValue args;
          args.Set("unload", unload);
          const base::Value call = RunTabCall(&call_tab, "discard", args, hooks);
          const std::string outcome = *call.GetDict().FindString("outcome");
          const std::string discard = already ? "already" : (available && accepts ? "discarded" : "refused");
          assert(outcome == (unload ? "unsupported" : discard));
          assert(call_tab.discarded_ == (unload ? already : (already || (available && accepts))));
          if (unload) {
            base::Value untouched;
            DesktopTabCallReply refused = base::BindOnce([&](base::Value v) { untouched = std::move(v); });
            assert(!DispatchDesktopTabOp(&op_tab, "unloadKeepingHistory", base::DictValue(), refused, hooks));
            assert(untouched.is_none() && op_tab.discarded_ == already);
          } else {
            const base::Value op = RunTabOp(&op_tab, "discard", base::DictValue(), hooks);
            assert(op.is_bool() && op.GetBool() == (discard == "discarded"));
          }
        }
      }
    }
  }
  Unit::available = false;
  Unit::discard = nullptr;
}

void TestNativeViewReplyShape() {
  base::DictValue none;
  assert(WantsDesktopPageView(none));
  base::DictValue page;
  page.Set("which", 0);
  assert(WantsDesktopPageView(page));
  base::DictValue devtools;
  devtools.Set("which", 1);
  assert(!WantsDesktopPageView(devtools));
  base::DictValue bad;
  bad.Set("which", "page");
  assert(!WantsDesktopPageView(bad));
  assert(DesktopNativeViewReply(0).is_none());
  const base::Value handle = DesktopNativeViewReply(18446744073709551615ull);
  assert(*handle.GetDict().FindString("handle") == "18446744073709551615");
}

void TestSharedEngineOpsServeEveryDesktopHost() {
  base::DictValue args;
  args.Set("name", "Example");
  args.Set("keyword", "ex");
  args.Set("url", "https://example.org/?q=%s");
  g_search_engine_requests.clear();
  g_search_engine_error.reset();
  auto ok = DispatchDesktopEngineOp("setDefaultSearchEngine", args, DesktopEngineOpHooks());
  assert(ok && ok->GetDict().FindBool("ok") == true);
  assert(g_search_engine_requests == std::vector<std::string>{"Example|ex|https://example.org/?q=%s"});
  g_search_engine_error = "No installed search engine named Example";
  auto refused = DispatchDesktopEngineOp("setDefaultSearchEngine", args, DesktopEngineOpHooks());
  assert(refused && *refused->GetDict().FindString("error") == "No installed search engine named Example");
  g_search_engine_error.reset();

}

int main() {
  TestWindowOps();
  TestTabOps();
  TestDiscardAndUnloadShareOneOutcome();
  TestNativeViewReplyShape();
  TestSharedEngineOpsServeEveryDesktopHost();
  TestEngineOpsAndInstallPrompt();
  TestDesktopMediaPolicy();
  TestEnterPipAndMediaCommands();
  return 0;
}
'''


OBSERVER_TEST_MAIN = r'''
#include <cassert>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "ardia/desktop/ac_desktop_tab_observer.h"
#include "base/functional/bind.h"
#include "base/time/time.h"
#include "base/task/single_thread_task_runner.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "components/javascript_dialogs/app_modal_dialog_controller.h"
#include "content/public/browser/media_session.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/web_contents.h"
#include "ui/gfx/image/image.h"

#include "ardia/desktop/ac_desktop_host_core.h"
#include "ardia/desktop/ac_desktop_extension_windows.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "content/public/browser/render_widget_host_view.h"

bool (*g_ardia_linux_off_the_record_navigation)(content::WebContents*, const GURL&) = nullptr;
bool (*g_ardia_linux_present_companion)(BrowserWindowInterface*, bool) = nullptr;
bool (*g_ardia_linux_target_url)(content::WebContents*, const GURL&) = nullptr;
bool (*g_ardia_linux_renderer_unresponsive)(content::WebContents*, content::RenderWidgetHost*,
                                           const base::RepeatingClosure&) = nullptr;
bool (*g_ardia_linux_renderer_responsive)(content::WebContents*, content::RenderWidgetHost*) = nullptr;

namespace content {
void (*g_ardia_media_volume)(WebContents*, const MediaPlayerId&, double) = nullptr;
}

namespace content {
WebContents::~WebContents() {
  auto list = observers_;
  observers_.clear();
  for (auto* o : list) {
    o->WebContentsDestroyed();
    o->ClearWebContents();
  }
}
}

namespace {

using namespace ardia::desktop;
using media_session::mojom::MediaAudioVideoState;
using media_session::mojom::MediaPlaybackState;
using media_session::mojom::MediaSessionAction;
using media_session::mojom::MediaSessionImageType;
using media_session::mojom::MediaSessionInfo;

struct SentEvent {
  std::string topic;
  base::DictValue payload;
};

media_session::mojom::MediaSessionInfoPtr MakeInfo(
    MediaSessionInfo::SessionState state,
    MediaPlaybackState playback,
    bool controllable,
    std::vector<MediaAudioVideoState> av_states) {
  auto info = std::make_unique<MediaSessionInfo>();
  info->state = state;
  info->playback_state = playback;
  info->is_controllable = controllable;
  info->audio_video_states = std::move(av_states);
  return info;
}

void TestPrivateLinks(DesktopExtensionWindowsDelegate& host, content::WebContents* page,
                      std::vector<base::DictValue>& sent) {
  auto& open = g_ardia_linux_off_the_record_navigation;
  assert(open && !open(nullptr, GURL("https://example.org/")));
  for (const char* other : {"", "javascript:alert(1)", "chrome://settings/", "chrome-extension://id/page.html"}) {
    assert(!open(page, GURL(other)));
  }
  assert(!open(page, GURL("https://example.org/" + std::string(32 * 1024, 'a'))));
  assert(open(page, GURL("https://example.org/")));
  assert(sent.size() == 1 && *sent[0].FindString("name") == "openWindow");
  const auto* data = sent[0].FindDict("data");
  assert(*data->FindString("url") == "https://example.org/");
  assert(*data->FindString("disposition") == "incognito" && data->FindBool("userGesture") == true);
  sent.clear();
  Profile work("/profiles/Work"), private_work("/profiles/Work", true, &work);
  content::WebContents popup(&private_work);
  assert(!open(&popup, GURL("https://example.org/")));
  host.work = &work;
  assert(open(&popup, GURL("file:///tmp/a.html")));
  assert(host.events.size() == 1 && *host.events[0].FindString("event") == "openPrivateLink");
  assert(*host.events[0].FindString("profile") == "Work");
  assert(*host.events[0].FindString("url") == "file:///tmp/a.html");
  host.events.clear();
  host.work = nullptr;
}

void TestHostHooks() {
  DesktopExtensionWindowsDelegate host;
  BrowserWindowInterface browser, other;
  host.owned = &browser;
  InstallDesktopHostHooks(host);
  assert(g_ardia_linux_present_companion && g_ardia_linux_target_url);
  assert(g_ardia_linux_renderer_unresponsive && g_ardia_linux_renderer_responsive);
  auto& present = g_ardia_linux_present_companion;
  auto& hover = g_ardia_linux_target_url;
  auto& hang = g_ardia_linux_renderer_unresponsive;
  auto& recover = g_ardia_linux_renderer_responsive;
  assert(!present(nullptr, true) && !present(&other, true) && !present(&browser, false));
  assert(present(&browser, true) && host.events.empty());
  browser.model.InsertWebContentsAt(0, std::make_unique<content::WebContents>(nullptr, 1), 1);
  auto* page = browser.model.GetActiveWebContents();
  content::RenderWidgetHost first, second;
  second.id = 2;
  content::RenderWidgetHostView view;
  first.view = &view;
  int restarts = 0;
  base::RepeatingClosure restart = base::BindRepeating([&] { ++restarts; });
  const GURL link("https://example.org/");
  assert(!hover(nullptr, link) && !hover(page, link) && !hang(page, &first, restart));
  std::vector<base::DictValue> sent;
  DesktopTabObserverDelegate delegate;
  delegate.send = base::BindRepeating([&](std::string_view, base::DictValue data) {
    sent.push_back(std::move(data));
  });
  auto* tab = DesktopTabObserver::Attach(page, "tab", delegate);
  TestPrivateLinks(host, page, sent);
  for (bool attached : {false, true}) {
    host.parent = attached;
    for (bool pip : {false, true}) {
      PictureInPictureWindowManager::GetInstance()->active_ = pip ? page : nullptr;
      for (bool activate : {false, true}) {
        assert(present(&browser, activate) == activate);
        if (activate && attached) {
          assert(host.events.size() == 1);
          auto& event = host.events[0];
          assert(*event.FindString("event") == "activation" && *event.FindString("key") == "tab");
          assert(*event.FindString("reason") == (pip ? "pictureInPicture" : "page"));
          host.events.clear();
        }
        assert(host.events.empty());
      }
    }
  }
  PictureInPictureWindowManager::GetInstance()->active_ = nullptr;
  assert(hover(page, link) && hover(page, GURL()));
  assert(sent.size() == 2 && *sent[0].FindString("name") == "status");
  assert(*sent[0].FindDict("data")->FindString("text") == link.spec());
  assert(sent[1].FindDict("data")->FindString("text")->empty());
  sent.clear();
  view.popup = true;
  assert(!hang(page, &first, restart) && !hang(page, nullptr, restart));
  view.popup = false;
  assert(hang(page, &first, restart) && !recover(page, &second));
  assert(hang(page, &second, restart) && recover(page, &first));
  assert(sent.size() == 2 && *sent.back().FindString("name") == "unresponsive");
  assert(recover(page, &second) && *sent.back().FindString("name") == "responsive");
  assert(!recover(page, &second));
  for (bool another : {false, true}) {
    content::RenderWidgetHost closing;
    closing.id = 3;
    assert(hang(page, &closing, restart));
    if (another) assert(hang(page, &first, restart));
    if (closing.observer) closing.observer->RenderWidgetHostDestroyed(&closing);
    assert(!closing.observer);
    if (another) {
      assert(*sent.back().FindString("name") == "unresponsive");
      assert(recover(page, &first));
    }
    assert(*sent.back().FindString("name") == "responsive");
  }
  assert(hang(page, &first, restart) && hang(page, &second, restart));
  tab->ResolveUnresponsive(false);
  tab->ResolveUnresponsive(false);
  assert(restarts == 2);
  for (bool live : {false, true}) {
    for (bool hung : {false, true}) {
      content::RenderWidgetHost::live = live ? &first : nullptr;
      first.hung = hung;
      assert(hang(page, &first, restart));
      tab->ResolveUnresponsive(true);
      assert(first.proc_.shutdowns == (live && hung));
    }
  }
  content::RenderWidgetHost::live = nullptr;
  assert(hang(page, &second, restart));
  tab->ReleaseKey();
  assert(restarts == 3 && !recover(page, &second));
  assert(!hover(page, link) && !hang(page, &first, restart));
  assert(present(&browser, true) && host.events.empty());
  UninstallDesktopHostHooks();
  assert(!hover && !present && !hang && !recover && !g_ardia_linux_off_the_record_navigation);
  browser.model.tabs_.clear();
  assert(!first.observer && !second.observer);
}

void TestDesktopDevToolsLifetime() {
  std::vector<SentEvent> sent;
  DesktopTabObserverDelegate delegate;
  delegate.send = base::BindRepeating([&](std::string_view topic, base::DictValue payload) {
    sent.push_back({std::string(topic), std::move(payload)});
  });
  auto expect = [&](std::string key, bool open) {
    assert(sent.size() == 1 && sent.front().topic == "bridge");
    const auto& event = sent.front().payload;
    assert(*event.FindString("event") == "devToolsChanged");
    assert(*event.FindString("key") == key && event.FindBool("open") == open);
    sent.clear();
  };
  DevToolsWindow first, second;
  auto a = std::make_unique<content::WebContents>(nullptr, 1);
  auto b = std::make_unique<content::WebContents>(nullptr, 2);
  auto* observer = DesktopTabObserver::Attach(a.get(), "a", delegate);
  assert(sent.empty());
  DevToolsWindow::windows[a.get()] = &first;
  DevToolsWindow::ardia_devtools_changed(a.get());
  expect("a", true);
  DevToolsWindow::ardia_devtools_changed(a.get());
  DevToolsWindow::windows[b.get()] = &second;
  DevToolsWindow::ardia_devtools_changed(b.get());
  assert(sent.empty());
  DesktopTabObserver::Attach(b.get(), "b", delegate);
  expect("b", true);
  DevToolsWindow::windows.erase(a.get());
  DevToolsWindow::ardia_devtools_changed(a.get());
  expect("a", false);
  DevToolsWindow::windows[a.get()] = &first;
  DevToolsWindow::ardia_devtools_changed(a.get());
  expect("a", true);
  observer->ReleaseKey(true);
  assert(sent.size() == 2 && sent.back().topic == "tab");
  assert(*sent.back().payload.FindString("name") == "windowClose");
  sent.pop_back();
  expect("a", false);
  DevToolsWindow::ardia_devtools_changed(a.get());
  assert(sent.empty());
  b.reset();
  expect("b", false);
  DevToolsWindow::windows.clear();
}

void TestPageQuestionsNameTheirTab() {
  std::vector<std::string> asked;
  DesktopTabObserverDelegate delegate;
  delegate.send = base::BindRepeating([&](std::string_view topic, base::DictValue payload) {
    assert(topic == "tab" && *payload.FindString("name") == "questionShown");
    asked.push_back(*payload.FindString("key"));
  });
  content::WebContents first(nullptr, 1), second(nullptr, 2), unwatched(nullptr, 3);
  auto* observer = DesktopTabObserver::Attach(&first, "first", delegate);
  DesktopTabObserver::Attach(&second, "second", delegate);
  auto show = [](content::WebContents* contents) {
    javascript_dialogs::AppModalDialogController dialog{contents};
    javascript_dialogs::AppModalDialogObserver::installed->Notify(&dialog);
  };
  show(&second);
  show(&first);
  assert((asked == std::vector<std::string>{"second", "first"}));
  observer->ReleaseKey();
  for (auto* silent : {&first, &unwatched, static_cast<content::WebContents*>(nullptr)}) show(silent);
  assert(asked.size() == 2);
}

void TestDesktopTabObserverMediaSession() {
  std::vector<SentEvent> sent;
  auto make_delegate = [&]() {
    DesktopTabObserverDelegate d;
    d.send = base::BindRepeating([&](std::string_view topic, base::DictValue payload) {
      sent.push_back({std::string(topic), std::move(payload)});
    });
    return d;
  };

  auto wc = std::make_unique<content::WebContents>(nullptr, 1);
  wc->main_frame_.url_ = GURL("https://watch.ardia.test/v/1");
  wc->main_frame_.origin_ = url::Origin::Create(GURL("https://watch.ardia.test"));

  DesktopTabObserver* obs = DesktopTabObserver::Attach(wc.get(), "t1", make_delegate());
  assert(obs != nullptr);
  assert(!obs->media_session_active());
  assert(!obs->media_session_playing());
  assert(!obs->media_session_has_video());
  assert(!obs->media_session_controllable());

  content::MediaSession session;
  content::MediaSession::Sessions()[wc.get()] = &session;
  obs->MediaSessionCreated(&session);
  assert(session.observers_.size() == 1);
  assert(session.observers_[0] == obs);

  obs->MediaSessionInfoChanged(MakeInfo(
      MediaSessionInfo::SessionState::kInactive,
      MediaPlaybackState::kPaused, false, {}));
  assert(sent.empty());

  base::g_test_now_ms = 1700000000000.0;
  base::g_test_ticks_s = 100.0;
  obs->MediaSessionInfoChanged(MakeInfo(
      MediaSessionInfo::SessionState::kActive,
      MediaPlaybackState::kPlaying, true, {MediaAudioVideoState::kAudioVideo}));
  assert(obs->media_session_active());
  assert(obs->media_session_playing());
  assert(obs->media_session_has_video());
  assert(obs->media_session_controllable());
  assert(sent.size() == 1);
  assert(sent[0].topic == "bridge");
  assert(*sent[0].payload.FindString("event") == "pageMessage");
  assert(*sent[0].payload.FindString("key") == "t1");
  assert(*sent[0].payload.FindString("kind") == "nowPlaying");
  assert(*sent[0].payload.FindString("frame") == "");
  assert(sent[0].payload.FindBool("main") == true);
  assert(*sent[0].payload.FindString("origin") == "https://watch.ardia.test");
  const std::string& first_json = *sent[0].payload.FindString("json");
  assert(first_json.find("\"playbackState\":\"playing\"") != std::string::npos);
  assert(first_json.find("\"hasVideo\":true") != std::string::npos);
  assert(first_json.find("\"controllable\":true") != std::string::npos);

  obs->MediaSessionInfoChanged(MakeInfo(
      MediaSessionInfo::SessionState::kActive,
      MediaPlaybackState::kPlaying, true, {MediaAudioVideoState::kAudioVideo}));
  assert(sent.size() == 1);

  media_session::MediaMetadata meta;
  meta.title = u"Live \U0001F3B5 Stream";
  meta.artist = u"Creator";
  meta.album = u"Show";
  obs->MediaSessionMetadataChanged(meta);
  assert(sent.size() == 2);
  const std::string& meta_json = *sent[1].payload.FindString("json");
  assert(meta_json.find("\"title\":\"Live \xF0\x9F\x8E\xB5 Stream\"") != std::string::npos);
  assert(meta_json.find("\"artist\":\"Creator\"") != std::string::npos);
  assert(meta_json.find("\"album\":\"Show\"") != std::string::npos);

  obs->MediaSessionActionsChanged({
      MediaSessionAction::kPlay,
      MediaSessionAction::kPause,
      MediaSessionAction::kPlay,
      MediaSessionAction::kNextTrack,
      MediaSessionAction::kRaise,
  });
  assert(sent.size() == 3);
  const std::string& actions_json = *sent[2].payload.FindString("json");
  assert(actions_json.find("\"actions\":[\"play\",\"pause\",\"nexttrack\"]") != std::string::npos);

  base::flat_map<MediaSessionImageType, std::vector<media_session::MediaImage>> images;
  images[MediaSessionImageType::kArtwork] = {
      {GURL("javascript:alert(1)"), {gfx::Size(1024, 1024)}},
      {GURL("https://img.ardia.test/small.png"), {gfx::Size(64, 64)}},
      {GURL("https://img.ardia.test/large.png"), {gfx::Size(512, 512)}},
  };
  obs->MediaSessionImagesChanged(images);
  assert(sent.size() == 4);
  assert(sent[3].payload.FindString("json")->find("\"artwork\":\"https://img.ardia.test/large.png\"") != std::string::npos);

  obs->MediaSessionPositionChanged(
      media_session::MediaPosition(1.0, base::Seconds(180.0), base::Seconds(10.0), base::TimeTicks{100.0}));
  assert(sent.size() == 5);
  assert(sent[4].payload.FindString("json")->find("\"duration\":180") != std::string::npos);

  base::g_test_now_ms += 2000.0;
  base::g_test_ticks_s += 2.0;
  obs->MediaSessionPositionChanged(
      media_session::MediaPosition(1.0, base::Seconds(180.0), base::Seconds(12.0), base::TimeTicks{102.0}));
  assert(sent.size() == 5);

  obs->MediaSessionPositionChanged(
      media_session::MediaPosition(1.0, base::Seconds(180.0), base::Seconds(90.0), base::TimeTicks{102.0}));
  assert(sent.size() == 6);
  assert(sent[5].payload.FindString("json")->find("\"position\":90") != std::string::npos);

  DesktopTabObserver::Attach(wc.get(), "t1-renamed", make_delegate());
  assert(sent.size() == 7);
  assert(*sent[6].payload.FindString("key") == "t1-renamed");

  obs->MediaSessionInfoChanged(MakeInfo(
      MediaSessionInfo::SessionState::kInactive,
      MediaPlaybackState::kPaused, false, {}));
  assert(!obs->media_session_active());
  assert(!obs->media_session_playing());
  assert(!obs->media_session_has_video());
  assert(sent.size() == 8);
  assert(*sent[7].payload.FindString("kind") == "nowPlaying");
  assert(*sent[7].payload.FindString("json") == "null");

  obs->MediaSessionInfoChanged(MakeInfo(
      MediaSessionInfo::SessionState::kInactive,
      MediaPlaybackState::kPaused, false, {}));
  assert(sent.size() == 8);

  wc->main_frame_.origin_ = url::Origin();
  obs->MediaSessionInfoChanged(MakeInfo(
      MediaSessionInfo::SessionState::kActive,
      MediaPlaybackState::kPlaying, true, {MediaAudioVideoState::kVideoOnly}));
  assert(sent.size() == 9);
  assert(*sent[8].payload.FindString("origin") == "");

  obs->PrimaryMainFrameRenderProcessGone(base::TERMINATION_STATUS_NORMAL_TERMINATION);
  assert(obs->media_session_active());
  assert(sent.size() == 9);

  obs->PrimaryMainFrameRenderProcessGone(base::TERMINATION_STATUS_PROCESS_CRASHED);
  assert(!obs->media_session_active());
  assert(sent.size() == 11);
  assert(sent[9].topic == "bridge" && *sent[9].payload.FindString("json") == "null");
  assert(sent[10].topic == "tab" && *sent[10].payload.FindString("name") == "crashed");
  const auto* crash = sent[10].payload.FindDict("data");
  assert(crash && crash->FindString("status") && *crash->FindString("status") == "crashed");
  assert(crash->FindInt("code") == -139);
  obs->PrimaryMainFrameRenderProcessGone(base::TERMINATION_STATUS_LAUNCH_FAILED);
  assert(*sent.back().payload.FindDict("data")->FindString("status") == "launchFailed");
  sent.pop_back();
  obs->PrimaryMainFrameRenderProcessGone(base::TERMINATION_STATUS_INTEGRITY_FAILURE);
  assert(*sent.back().payload.FindDict("data")->FindString("status") == "integrity");
  sent.pop_back();

  obs->MediaSessionInfoChanged(MakeInfo(
      MediaSessionInfo::SessionState::kActive,
      MediaPlaybackState::kPlaying, true, {MediaAudioVideoState::kAudioOnly}));
  assert(obs->media_session_active() && !obs->media_session_has_video());
  assert(sent.size() == 12);

  obs->WasDiscarded();
  assert(obs->media_session_active() && sent.size() == 12);
  wc->discarded_ = true;
  obs->WasDiscarded();
  assert(!obs->media_session_active());
  assert(sent.size() == 14);
  assert(sent[12].topic == "bridge" && *sent[12].payload.FindString("json") == "null");
  assert(sent[13].topic == "tab" && *sent[13].payload.FindString("name") == "discarded");

  auto pre = std::make_unique<content::WebContents>(nullptr, 2);
  content::MediaSession pre_session;
  content::MediaSession::Sessions()[pre.get()] = &pre_session;
  DesktopTabObserver* pre_obs = DesktopTabObserver::Attach(pre.get(), "t2", make_delegate());
  assert(pre_obs != nullptr);
  assert(pre_session.observers_.size() == 1);
  assert(pre_session.observers_[0] == pre_obs);

  wc.reset();
  pre.reset();
  content::MediaSession::Sessions().clear();
}

}

void TestThePagesVolumeReachesTheApp() {
  using Observer = content::WebContentsObserver;
  using media_session::MediaPosition;
  using media_session::mojom::MediaPlaybackState;
  const auto playing = [] { return MakeInfo(MediaSessionInfo::SessionState::kActive, MediaPlaybackState::kPlaying, true, {}); };
  std::vector<SentEvent> sent;
  DesktopTabObserverDelegate delegate;
  delegate.send = base::BindRepeating([&](std::string_view topic, base::DictValue payload) {
    if (topic == "bridge") sent.push_back({std::string(topic), std::move(payload)});
  });
  auto wc = std::make_unique<content::WebContents>(nullptr, 5);
  auto* tab = DesktopTabObserver::Attach(wc.get(), "t-volume", std::move(delegate));
  Observer* observer = tab;
  const auto volume_in = [](const SentEvent& event) {
    const std::string& json = *event.payload.FindString("json");
    const std::string field = "\"volume\":";
    const size_t at = json.find(field);
    return at == std::string::npos ? std::string() : json.substr(at + field.size(), json.find_first_of(",}", at) - at - field.size());
  };
  const auto volume = [&] { return volume_in(sent.back()); };
  const auto fire = [] { assert(base::OneShotTimer::delay == 0.1); return base::OneShotTimer::Fire(); };
  sent.clear();
  base::OneShotTimer::task = nullptr;

  content::MediaPlayerId song;
  song.player_id = 1;
  content::MediaPlayerId advert;
  advert.player_id = song.player_id;
  advert.frame_routing_id.frame_routing_id = song.frame_routing_id.frame_routing_id + 1;
  content::g_ardia_media_volume(wc.get(), song, 0.9);
  observer->MediaStartedPlaying({false, true}, song);
  assert(!base::OneShotTimer::task && sent.empty());
  tab->MediaSessionInfoChanged(playing());
  assert(sent.size() == 1 && volume() == "0.9");

  for (int step = 1; step <= 50; ++step) content::g_ardia_media_volume(wc.get(), song, step / 100.0);
  assert(sent.size() == 1 && fire() && sent.size() == 2 && volume() == "0.5" && !fire());
  content::g_ardia_media_volume(wc.get(), song, 0.75);
  for (int frame = 1; frame <= 5; ++frame) tab->MediaSessionPositionChanged(MediaPosition(1.0, base::Seconds(20), base::Seconds(2.0 * frame)));
  for (size_t at = 2; at < sent.size(); ++at) assert(volume_in(sent[at]) == "0.5");
  assert(sent.size() == 7 && fire() && sent.size() == 8 && volume() == "0.75");
  tab->MediaSessionPositionChanged(std::nullopt);
  sent.resize(2);
  content::g_ardia_media_volume(wc.get(), song, 0.5);
  assert(fire() && sent.size() == 3 && volume() == "0.5");
  sent.resize(2);

  content::g_ardia_media_volume(wc.get(), advert, 0);
  observer->MediaStartedPlaying({true, true}, advert);
  assert(fire() && sent.size() == 2);
  content::g_ardia_media_volume(wc.get(), song, 0);
  assert(fire() && sent.size() == 3 && volume() == "0");
  content::g_ardia_media_volume(wc.get(), advert, 0.25);
  assert(fire() && sent.size() == 4 && volume() == "0.25");
  assert(tab->heard_player()->frame_routing_id == advert.frame_routing_id);
  observer->MediaStoppedPlaying({true, true}, advert, Observer::MediaStoppedReason::kUnspecified);
  assert(fire() && sent.size() == 5 && volume() == "0");

  observer->MediaStartedPlaying({true, true}, advert);
  content::g_ardia_media_volume(wc.get(), advert, 0.25);
  assert(volume() == "0" && tab->heard_player()->frame_routing_id == song.frame_routing_id);
  assert(fire() && sent.size() == 6 && volume() == "0.25");
  observer->MediaDestroyed(advert);
  assert(volume() == "0.25" && tab->heard_player()->frame_routing_id == advert.frame_routing_id);
  assert(fire() && sent.size() == 7 && volume() == "0");
  assert(tab->heard_player()->frame_routing_id == song.frame_routing_id);

  tab->MediaSessionInfoChanged(MakeInfo(MediaSessionInfo::SessionState::kInactive, MediaPlaybackState::kPaused, false, {}));
  observer->MediaDestroyed(song);
  assert(!base::OneShotTimer::task && !tab->heard_player());
  content::g_ardia_media_volume(wc.get(), song, 0.5);
  observer->MediaStartedPlaying({false, true}, song);
  assert(!base::OneShotTimer::task && tab->heard_player()->frame_routing_id == song.frame_routing_id);
  tab->MediaSessionInfoChanged(playing());

  content::g_ardia_media_volume(wc.get(), song, 1);
  assert(base::OneShotTimer::task);
  observer->WebContentsDestroyed();
  assert(!base::OneShotTimer::task);
  wc.reset();
  auto other = std::make_unique<content::WebContents>(nullptr, 6);
  content::g_ardia_media_volume(other.get(), song, 1);
  assert(!base::OneShotTimer::task);
}

void TestFaviconUpdatesIncludeClears() {
  std::vector<SentEvent> sent;
  DesktopTabObserverDelegate delegate;
  delegate.send = base::BindRepeating([&](std::string_view topic, base::DictValue payload) {
    sent.push_back({std::string(topic), std::move(payload)});
  });
  auto wc = std::make_unique<content::WebContents>(nullptr, 4);
  auto* observer = DesktopTabObserver::Attach(wc.get(), "t-icon", std::move(delegate));
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
  for (const std::string url : {"https://chat.test/icon.png", "data:image/png;base64,AAAA",
                                "https://chat.test/icon.png", ""}) {
    sent.clear();
    observer->OnFaviconUpdated(nullptr, favicon::FaviconDriverObserver::NON_TOUCH_16_DIP,
                               GURL(url), true, gfx::Image());
    assert(sent.size() == 1);
    assert(*sent[0].payload.FindString("name") == "favicon");
    const auto* data = sent[0].payload.FindDict("data");
    assert(*data->FindString("url") == url);
    assert(data->FindList("urls")->size() == (url.empty() ? 0u : 1u));
  }
  wc.reset();
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
}

void TestSubframeLoadsSendNoNavigation() {
  std::vector<SentEvent> sent;
  DesktopTabObserverDelegate delegate;
  delegate.send = base::BindRepeating([&](std::string_view topic, base::DictValue payload) {
    sent.push_back({std::string(topic), std::move(payload)});
  });
  auto wc = std::make_unique<content::WebContents>(nullptr, 2);
  wc->main_frame_.url_ = GURL("https://bench.ardia.test/");
  content::WebContentsObserver* observer =
      DesktopTabObserver::Attach(wc.get(), "t-loads", std::move(delegate));
  assert(observer != nullptr);
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
  sent.clear();
  for (int frame = 0; frame < 200; ++frame) {
    observer->DidStartLoading();
    observer->DidStopLoading();
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
  for (const SentEvent& event : sent) {
    const std::string* name = event.payload.FindString("name");
    assert(!(event.topic == "tab" && name && *name == "navigation"));
  }
  wc.reset();
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
}

void TestSameUrlCrashRecovery() {
  std::vector<SentEvent> sent;
  DesktopTabObserverDelegate delegate;
  delegate.send = base::BindRepeating([&](std::string_view topic, base::DictValue payload) {
    sent.push_back({std::string(topic), std::move(payload)});
  });
  auto wc = std::make_unique<content::WebContents>(nullptr, 3);
  content::WebContentsObserver* observer =
      DesktopTabObserver::Attach(wc.get(), "t-reload", std::move(delegate));
  content::NavigationHandle navigation;
  navigation.url_ = GURL("https://reload.ardia.test/");
  wc->main_frame_.url_ = navigation.url_;
  auto finish = [&](int expected) {
    sent.clear();
    observer->DidFinishNavigation(&navigation);
    base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
    for (const auto& event : sent) {
      const auto* name = event.payload.FindString("name");
      if (name && *name == "navigation") {
        const auto* data = event.payload.FindDict("data");
        assert(*data->FindString("committedUrl") == navigation.url_.spec());
        assert(data->FindInt("documentCount") == expected);
        return;
      }
    }
    assert(false);
  };
  navigation.committed = true;
  finish(1);
  observer->PrimaryMainFrameRenderProcessGone(base::TERMINATION_STATUS_PROCESS_CRASHED);
  assert(*sent.back().payload.FindString("name") == "crashed");
  navigation.committed = false;
  finish(1);
  navigation.committed = true;
  navigation.primary = false;
  observer->DidFinishNavigation(&navigation);
  navigation.primary = true;
  navigation.same_document = true;
  finish(1);
  navigation.same_document = false;
  navigation.error_page = true;
  finish(1);
  navigation.error_page = false;
  finish(2);
  wc.reset();
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
}

void TestMainFrameStartWhileLoadingUpdatesVisibleUrl() {
  std::vector<SentEvent> sent;
  DesktopTabObserverDelegate delegate;
  delegate.send = base::BindRepeating([&](std::string_view topic, base::DictValue payload) {
    sent.push_back({std::string(topic), std::move(payload)});
  });
  auto wc = std::make_unique<content::WebContents>(nullptr, 3);
  content::WebContentsObserver* observer =
      DesktopTabObserver::Attach(wc.get(), "t-nav", std::move(delegate));
  assert(observer != nullptr);
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
  sent.clear();

  content::NavigationHandle first;
  first.url_ = GURL("https://first.ardia.test/");
  wc->main_frame_.url_ = first.url_;
  wc->shows_loading_ui_ = true;
  observer->DidStartNavigation(&first);
  assert(sent.size() == 1);
  assert(sent[0].topic == "tab");
  assert(*sent[0].payload.FindString("name") == "navigation");
  assert(*sent[0].payload.FindDict("data")->FindString("url") == "https://first.ardia.test/");
  assert(sent[0].payload.FindDict("data")->FindBool("isLoading") == true);

  sent.clear();
  observer->WasDiscarded();
  assert(sent.empty());

  content::NavigationHandle second;
  second.url_ = GURL("https://second.ardia.test/");
  wc->main_frame_.url_ = second.url_;
  observer->DidStartNavigation(&second);
  assert(sent.empty());
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
  assert(sent.size() == 1);
  assert(sent[0].topic == "tab");
  assert(*sent[0].payload.FindString("name") == "navigation");
  assert(*sent[0].payload.FindDict("data")->FindString("url") == "https://second.ardia.test/");
  assert(sent[0].payload.FindDict("data")->FindBool("isLoading") == true);

  wc.reset();
  base::SingleThreadTaskRunner::GetCurrentDefault()->RunAll();
}

void TestCloseAfterUnloadHandlersRunsClosePageAndEnforcesDeadline() {
  auto* runner = base::SingleThreadTaskRunner::GetCurrentDefault();
  runner->Clear();

  std::vector<content::WebContents*> deleted;
  DesktopTabObserverDelegate delegate;
  delegate.delete_closed_tab = base::BindRepeating([&](content::WebContents* contents) {
    deleted.push_back(contents);
  });
  auto wc = std::make_unique<content::WebContents>(nullptr, 4);
  DesktopTabObserver* observer = DesktopTabObserver::Attach(wc.get(), "t-close", delegate);
  assert(observer != nullptr);
  assert(!observer->closing_after_unload());

  observer->CloseAfterUnloadHandlers(false);
  assert(observer->closing_after_unload());
  assert(wc->before_unload_calls_.size() == 1);
  assert(wc->before_unload_calls_[0] == true);
  assert(wc->close_page_calls_ == 0);

  static_cast<content::WebContentsObserver*>(observer)->BeforeUnloadFired(false);
  runner->RunImmediate();
  assert(wc->close_page_calls_ == 1);
  assert(deleted.empty());

  assert(runner->RunNextDelayed());
  assert(wc->close_page_calls_ == 1);
  assert(deleted.empty());

  assert(runner->RunNextDelayed());
  assert(deleted.size() == 1);
  assert(deleted[0] == wc.get());

  wc.reset();
  runner->RunAll();

  deleted.clear();
  auto closing_wc = std::make_unique<content::WebContents>(nullptr, 5);
  DesktopTabObserver* closing_obs =
      DesktopTabObserver::Attach(closing_wc.get(), "t-window-close", delegate);
  assert(closing_obs != nullptr);
  closing_obs->CloseAfterUnloadHandlers(true);
  assert(closing_obs->closing_after_unload());
  assert(closing_wc->before_unload_calls_.empty());
  assert(closing_wc->close_page_calls_ == 1);

  closing_wc.reset();
  runner->RunAll();
  assert(deleted.empty());
}

int main() {
  TestHostHooks();
  TestDesktopDevToolsLifetime();
  TestPageQuestionsNameTheirTab();
  TestDesktopTabObserverMediaSession();
  TestThePagesVolumeReachesTheApp();
  TestFaviconUpdatesIncludeClears();
  TestSubframeLoadsSendNoNavigation();
  TestMainFrameStartWhileLoadingUpdatesVisibleUrl();
  TestSameUrlCrashRecovery();
  TestCloseAfterUnloadHandlersRunsClosePageAndEnforcesDeadline();
  return 0;
}
'''


def _sanitizer_flags(compiler, scratch):
    probe_cc = pathlib.Path(scratch, 'san_probe.cc')
    probe_bin = pathlib.Path(scratch, 'san_probe')
    probe_cc.write_text('int main() { return 0; }\n')
    flags = ['-fsanitize=address,undefined', '-fno-omit-frame-pointer']
    built = subprocess.run(
        [compiler, '-std=c++20', *flags, str(probe_cc), '-o', str(probe_bin)],
        capture_output=True,
        text=True,
        timeout=60,
    )
    if built.returncode != 0:
        return []
    ran = subprocess.run([str(probe_bin)], capture_output=True, text=True, timeout=30)
    return flags if ran.returncode == 0 else []


@unittest.skipUnless(shutil.which(os.environ.get('CXX', 'c++')), 'no C++ compiler')
class SharedDesktopOpsTests(unittest.TestCase):
    def test_window_tab_and_engine_ops_compile_and_pass_against_stubs(self):
        compiler = os.environ.get('CXX', 'c++')
        with tempfile.TemporaryDirectory(prefix='ardia-desktop-shared-ops-') as scratch:
            main_cc = pathlib.Path(scratch, 'main.cc')
            main_cc.write_text(TEST_MAIN)
            binary = pathlib.Path(scratch, 'shared_ops_test')
            sanitizers = _sanitizer_flags(compiler, scratch)
            built = subprocess.run(
                [
                    compiler,
                    '-std=c++20',
                    '-O1',
                    *sanitizers,
                    '-Wall',
                    '-Wextra',
                    '-Werror',
                    '-Wno-unused-parameter',
                    '-I',
                    str(TESTS / 'window_ops'),
                    '-I',
                    str(TESTS / 'shared_ops'),
                    '-I',
                    str(TESTS / 'chromium'),
                    '-I',
                    str(SOURCE),
                    str(DESKTOP / 'ac_desktop_window_ops.cc'),
                    str(DESKTOP / 'ac_desktop_engine_ops.cc'),
                    str(DESKTOP / 'ac_desktop_tab_calls.cc'),
                    str(main_cc),
                    '-o',
                    str(binary),
                ],
                capture_output=True,
                text=True,
                timeout=180,
            )
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(binary)], capture_output=True, text=True, timeout=60)
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)

    def test_desktop_tab_observer_media_session_with_sanitizers(self):
        compiler = os.environ.get('CXX', 'c++')
        with tempfile.TemporaryDirectory(prefix='ardia-desktop-media-obs-') as scratch:
            main_cc = pathlib.Path(scratch, 'observer_main.cc')
            main_cc.write_text(OBSERVER_TEST_MAIN)
            binary = pathlib.Path(scratch, 'desktop_media_observer_test')
            sanitizers = _sanitizer_flags(compiler, scratch)
            built = subprocess.run(
                [
                    compiler,
                    '-std=c++20',
                    '-O1',
                    *sanitizers,
                    '-Wall',
                    '-Wextra',
                    '-Werror',
                    '-Wno-unused-parameter',
                    '-I',
                    str(TESTS / 'tab_observer'),
                    '-I',
                    str(TESTS / 'shared_ops'),
                    '-I',
                    str(TESTS / 'chromium'),
                    '-I',
                    str(SOURCE),
                    str(DESKTOP / 'ac_desktop_host_hooks.cc'),
                    str(DESKTOP / 'ac_desktop_tab_observer.cc'),
                    str(main_cc),
                    '-o',
                    str(binary),
                ],
                capture_output=True,
                text=True,
                timeout=180,
            )
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(binary)], capture_output=True, text=True, timeout=60)
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)


if __name__ == '__main__':
    unittest.main()
