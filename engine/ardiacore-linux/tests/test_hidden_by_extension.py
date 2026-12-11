from pathlib import Path
import unittest

from support import compile_and_run

ROOT = Path(__file__).resolve().parents[1]
LINUX = ROOT / 'src/ardia/linux'
REPO = ROOT.parents[1]


def body(source, start, end):
    text = source[source.index(start):]
    return text[:text.index(end)]


class HiddenTabReportTests(unittest.TestCase):
    def test_the_app_hears_each_change_once_and_a_contents_swap_unhides_a_hidden_tab(self):
        output = compile_and_run(self, 'hidden-tab-report', [ROOT / 'tests/hidden_tab_report_test.cc'])
        self.assertEqual(output, 'ok\n')


class AppHostHiddenByExtensionTests(unittest.TestCase):
    def setUp(self):
        self.host = (LINUX / 'ac_linux_app_host.cc').read_text()

    def test_the_host_subscribes_once_and_looks_the_tab_up(self):
        self.assertEqual(self.host.count('RegisterTabHiddenChangedCallback('), 1)
        start = body(self.host, '  bool StartLibrary(', '    dlerror();')
        self.assertIn('tab_hidden_subscription_ =\n        extensions::ExtensionTabUtil::RegisterTabHiddenChangedCallback(', start)
        self.assertIn('&LinuxAppHost::OnTabHiddenByExtensionChanged,\n                                weak_factory_.GetWeakPtr()', start)
        stop = body(self.host, '  void StopLibrary() {', '  void SetEventSink(')
        self.assertIn('tab_hidden_subscription_ = {};', stop)
        changed = body(self.host, '  void OnTabHiddenByExtensionChanged(', '  void OnClosingAllBrowsers(')
        self.assertIn('AppTabObserver::FromWebContents(contents)', changed)
        self.assertIn('observer->SendHiddenByExtension();', changed)

    def test_the_observer_sends_the_engine_state_through_its_report(self):
        send = body(self.host, 'void AppTabObserver::SendHiddenByExtension() {', 'void AppTabObserver::SendHiddenByExtensionNow() {')
        self.assertIn('if (key_.empty() || !web_contents()) {', send)
        self.assertIn('hidden_report_.Change(\n          extensions::ExtensionTabUtil::IsTabHidden(web_contents()))', send)
        self.assertIn('Send("hiddenByExtension", HiddenByExtensionData(web_contents(), *hidden));', send)
        self.assertLess(send.index('key_.empty()'), send.index('hidden_report_.Change('))

    def test_binding_reports_what_the_host_shows_and_sends_a_hidden_tab_at_once(self):
        bind = body(self.host, 'AppTabObserver* AppTabObserver::Bind(', 'int AppTabObserver::TabIdOf(')
        self.assertIn('extensions::ExtensionTabUtil::SetTabShownByHost(\n      contents, ShownByHost(contents).value_or(false));', bind)
        self.assertIn('observer->SendHiddenByExtension();', bind)
        self.assertLess(bind.index('observer->key_ = std::move(key);'), bind.index('observer->SendHiddenByExtension();'))

    def test_new_contents_take_over_the_report_and_correct_the_app(self):
        replace = body(self.host, '  void ReplaceTabContents(', '  void OnTabStripModelChanged(')
        continued = replace.index('new_observer->ContinueHiddenReport(*old_observer);')
        self.assertLess(replace.index('AppTabObserver::Bind(new_contents, key);'), continued)
        self.assertLess(continued, replace.index('new_observer->SendHiddenByExtension();'))
        self.assertLess(replace.index('new_observer->SendHiddenByExtension();'), replace.index('NoteTabShownByHost(new_contents, true);'))

    def test_the_app_can_show_a_hidden_tab(self):
        ops = body(self.host, '  void DispatchTabOp(', '    if (op == "closeDevTools") {')
        self.assertIn('if (op == "showHiddenByExtension") {\n      extensions::ExtensionTabUtil::ShowTab(contents);\n      reply.SendDict(OkDict());', ops)

    def test_every_show_and_hide_of_a_page_goes_through_the_host_shown_note(self):
        hide = body(self.host, '  void HidePage(', '  void CreateTab(')
        self.assertIn('NoteTabShownByHost(shown, false);', hide)
        self.assertEqual(self.host.count('NoteTabShownByHost(contents, true);'), 1)

    def test_the_host_shown_note_reaches_the_extension_rule(self):
        shown = (LINUX / 'ac_linux_host_shown.cc').read_text()
        note = body(shown, 'void NoteTabShownByHost(', 'std::optional<bool> ShownByHost(')
        self.assertIn('extensions::ExtensionTabUtil::SetTabShownByHost(contents, shown);', note)

    def test_the_command_name_matches_the_engine_crate(self):
        commands = (REPO / 'crates/ardia-engine/src/commands.rs').read_text()
        self.assertIn('Self::ShowHiddenByExtension => "showHiddenByExtension",', commands)
        self.assertIn('#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]\npub enum TabCommand {', commands)


class ActivationWaitsTests(unittest.TestCase):
    def test_a_switch_ends_once_the_old_tab_is_off_and_a_split_pane_never_holds_it(self):
        output = compile_and_run(self, 'activation-waits', [ROOT / 'tests/activation_waits_test.cc'])
        self.assertEqual(output, 'ok\n')


class AppHostActivationTests(unittest.TestCase):
    def setUp(self):
        self.host = (LINUX / 'ac_linux_app_host.cc').read_text()

    def test_the_host_subscribes_once_and_ends_every_wait_when_it_stops(self):
        self.assertEqual(self.host.count('RegisterTabActivationRequestedCallback('), 1)
        start = body(self.host, '  bool StartLibrary(', '    dlerror();')
        self.assertIn('&LinuxAppHost::OnTabActivationRequested,\n                                weak_factory_.GetWeakPtr()', start)
        stop = body(self.host, '  void StopLibrary() {', '  void SetEventSink(')
        self.assertIn('tab_activation_subscription_ = {};', stop)
        self.assertIn('activation_waits_.TakeAll()', stop)

    def test_a_request_waits_on_the_tabs_on_screen_in_that_window_and_tells_the_app(self):
        request = body(self.host, '  void OnTabActivationRequested(', '  void NoteActivationShown(')
        self.assertIn('found->second.shown == observer->key()) {\n      std::move(done).Run();\n      return;', request)
        self.assertIn('if (hosted.parent == window && !hosted.shown.empty()) {', request)
        self.assertIn('observer->Send(linux_app::kActivationRequestedEvent, base::DictValue());', request)
        shown = body(self.host, '  void NoteActivationShown(', '  void NoteActivationOffScreen(')
        self.assertIn('base::BindOnce(&LinuxAppHost::SettleActivation,', shown)

    def test_every_show_hide_and_close_reaches_the_waits(self):
        show = body(self.host, '  base::DictValue ShowTab(', '  base::DictValue CloseTab(')
        self.assertLess(show.index('NoteTabShownByHost(contents, true);'), show.index('NoteActivationShown(key, parent);'))
        hide = body(self.host, '  void HidePage(', '  void CreateTab(')
        self.assertIn('NoteActivationOffScreen(was_shown);', hide)
        close = body(self.host, '  base::DictValue CloseTab(', '  base::DictValue DiscardOffer(')
        self.assertIn('NoteActivationGone(key);', close)
        destroyed = body(self.host, '  void TabDestroyed(AppTabObserver* observer) {', ' private:')
        self.assertIn('NoteActivationGone(observer->key());', destroyed)
        removed = body(self.host, '    if (change.type() == TabStripModelChange::kRemoved) {', '        observer->ReleaseKey();\n        auto tab')
        self.assertNotIn('NoteActivationGone', removed)
        removed = body(self.host, '        observer->ReleaseKey();\n        auto tab = tabs_.find(key);', '    }\n  }')
        self.assertIn('NoteActivationGone(key);', removed)

    def test_the_hidden_report_names_the_extension_and_the_app_can_hide_for_one(self):
        data = body(self.host, 'base::DictValue HiddenByExtensionData(', 'void AppTabObserver::SendHiddenByExtension() {')
        self.assertIn('extensions::ExtensionTabUtil::GetTabHiddenBy(contents);\n      hidden && extension) {\n    data.Set("extension", *extension);', data)
        ops = body(self.host, '  void DispatchTabOp(', '    if (op == "closeDevTools") {')
        hide = body(ops, 'if (op == "hideForExtension") {', '      return;')
        self.assertIn('HideTabForExtension(\n              contents, StringArg(args, "extension"));', hide)
        self.assertIn('answer.Set("hidden", result == HideResult::kHidden);', hide)
        self.assertIn('answer.Set("pending", result == HideResult::kPending);', hide)

    def test_the_names_match_the_engine_crate(self):
        commands = (REPO / 'crates/ardia-engine/src/commands.rs').read_text()
        self.assertIn('"hideForExtension"', commands)
        desktop = (REPO / 'crates/ardia-engine/src/desktop.rs').read_text()
        self.assertIn('"activationRequested"', desktop)
        waits = (LINUX / 'ac_linux_activation_waits.h').read_text()
        self.assertIn('kActivationRequestedEvent[] = "activationRequested";', waits)


class PendingHideDroppedTests(unittest.TestCase):
    def setUp(self):
        self.host = (LINUX / 'ac_linux_app_host.cc').read_text()
        self.patch = (REPO / 'engine/patches/chromium-extension-tabs-hide.patch').read_text()
        win = REPO / 'scripts/windows/engine/src/ardia/win'
        self.win_host = (win / 'host.cc').read_text()
        self.win_tab_state = (win / 'tab_state.cc').read_text()
        self.mac_bridge = (REPO / 'engine/ardiacore/src/ardia/core/ac_tab_bridge.mm').read_text()

    def test_every_drop_of_a_pending_hide_tells_the_hosts(self):
        drop = body(self.patch, '+void DropPendingHide(content::WebContents* contents) {', '+void DropPendingHideOnActivation(')
        self.assertIn('PendingTabHideDroppedCallbacks().Notify(contents);', drop)
        self.assertIn('+    DropPendingHide(contents);', body(self.patch, '+void DropPendingHideOnActivation(tabs::TabInterface* tab) {', '+void DropPendingHideOnPin(tabs::TabInterface* tab, bool pinned) {'))
        self.assertIn('+    DropPendingHide(tab->GetContents());', body(self.patch, '+void DropPendingHideOnPin(tabs::TabInterface* tab, bool pinned) {', '+std::vector<base::WeakPtr<content::WebContents>> TabsWaitingToHide('))
        apply = body(self.patch, '+void ApplyPendingHides(', '+void DropPendingHides(')
        self.assertIn('if (!MayHideTabIn(extension, contents.get()) ||\n+        !ExtensionTabUtil::HideTab(contents.get(), extension.id())) {\n+      DropPendingHide(contents.get());', apply)
        drops = body(self.patch, '+void DropPendingHides(', '+class HiddenTabsRestorer ')
        self.assertIn('DropPendingHide(contents.get());', drops)
        show = body(self.patch, '+bool ExtensionTabUtil::ShowTab(', '+void ExtensionTabUtil::ShowTabsHiddenBy(')
        self.assertIn('if (was_pending) {\n+      PendingTabHideDroppedCallbacks().Notify(contents);', show)
        restorer = body(self.patch, '+class PendingTabHide ', '+class HiddenTabsRestorer ')
        self.assertEqual(restorer.count('RemoveUserData(PendingTabHide::UserDataKey())'), 1)

    def test_replaced_contents_drop_a_pending_hide_before_the_key_moves(self):
        replace = body(self.host, '  void ReplaceTabContents(', '  void OnTabStripModelChanged(')
        drop = replace.index('if (!extensions::ExtensionTabUtil::IsTabHidden(old_contents)) {\n      extensions::ExtensionTabUtil::ShowTab(old_contents);')
        self.assertLess(drop, replace.index('old_observer->ReleaseKey();'))
        self.assertLess(replace.index('const std::string key = old_observer->key();'), drop)

    def test_the_hosts_report_a_drop_even_without_a_change(self):
        self.assertEqual(self.host.count('RegisterPendingTabHideDroppedCallback('), 1)
        dropped = body(self.host, '  void OnPendingTabHideDropped(', '  void OnTabActivationRequested(')
        self.assertIn('observer->SendHiddenByExtensionNow();', dropped)
        now = body(self.host, 'void AppTabObserver::SendHiddenByExtensionNow() {', 'void AppTabObserver::ContinueHiddenReport(')
        self.assertIn('hidden_report_.Change(hidden);\n  Send("hiddenByExtension", HiddenByExtensionData(web_contents(), hidden));', now)
        stop = body(self.host, '  void StopLibrary() {', '  void SetEventSink(')
        self.assertIn('pending_hide_dropped_subscription_ = {};', stop)
        self.assertEqual(self.win_host.count('RegisterPendingTabHideDroppedCallback('), 1)
        self.assertIn('state->SendHiddenByExtensionNow();', self.win_host)
        self.assertIn('hidden_report_.Change(hidden);\n  Send("hiddenByExtension", HiddenByExtensionData(web_contents(), hidden));', self.win_tab_state)
        self.assertIn('RegisterPendingTabHideDroppedCallback(\n          base::BindRepeating(&TabBridge::OnHiddenByExtensionChanged,', self.mac_bridge)


class LazyTabTests(unittest.TestCase):
    def setUp(self):
        self.host = (LINUX / 'ac_linux_app_host.cc').read_text()
        self.lazy = (LINUX / 'ac_linux_lazy_tabs.h').read_text()
        self.win_host = (REPO / 'scripts/windows/engine/src/ardia/win/host.cc').read_text()

    def test_a_lazy_tab_is_restored_without_a_load(self):
        self.assertIn('chrome::RestoredTabLoadPolicy::kDeferUntilActivation);', self.lazy)
        self.assertIn('history.selected, std::string(), std::nullopt, false, false,', self.lazy)
        self.assertIn('kLazyTabsCapability[] = "ArdiaShell.lazyTabs";', self.lazy)
        create = body(self.host, '  void CreateTab(base::DictValue args', '  void FinishCreateTab(')
        self.assertIn('if (args.FindBool("lazy").value_or(false)) {\n      lazy = linux_app::LazyTabHistoryFrom(args);', create)
        self.assertIn('reply.SendError("a lazy tab needs a saved state or a url");', create)
        finish = body(self.host, '  void FinishCreateTab(', '  base::DictValue ShowTab(')
        self.assertLess(finish.index('base::AutoReset<bool> creating(&creating_tab_, true);'), finish.index('contents = linux_app::AddLazyTab(browser, *lazy);'))
        self.assertIn('if (url.empty() && !lazy) {', finish)
        for source in (self.host, self.win_host):
            self.assertIn('lazy = ', source)
            self.assertIn('AddLazyTab(browser, *lazy)', source)
            self.assertIn('kLazyTabsCapability', source)

    def test_showing_a_lazy_tab_loads_it(self):
        show = body(self.host, '  base::DictValue ShowTab(', '  base::DictValue CloseTab(')
        self.assertLess(show.index('NoteTabShownByHost(contents, true);'), show.index('contents->GetController().LoadIfNecessary();'))
        win_show = body(self.win_host, 'base::DictValue Host::ShowTab(', 'base::DictValue Host::CloseTab(')
        self.assertIn('contents->GetController().LoadIfNecessary();', win_show)

    def test_the_hosts_advertise_lazy_tabs_in_host_info(self):
        info = body(self.host, '  base::DictValue HostInfo() const {', '  base::DictValue ListTabs() const {')
        self.assertIn('result.Set("capabilities",\n               base::ListValue().Append(linux_app::kLazyTabsCapability));', info)
        win_info = body(self.win_host, 'base::DictValue Host::Info() {', '  return result;')
        self.assertIn('result.Set("capabilities", base::ListValue().Append(', win_info)


class WindowsHostActivationTests(unittest.TestCase):
    def setUp(self):
        win = REPO / 'scripts/windows/engine/src/ardia/win'
        self.host = (win / 'host.cc').read_text()
        self.tab_state = (win / 'tab_state.cc').read_text()

    def test_the_windows_host_follows_the_same_waits(self):
        self.assertEqual(self.host.count('RegisterTabActivationRequestedCallback('), 1)
        show = body(self.host, 'base::DictValue Host::ShowTab(', 'base::DictValue Host::CloseTab(')
        self.assertIn('NoteActivationShown(key, parent);', show)
        hide = body(self.host, 'void Host::Hide(Browser* browser, Hosted& hosted) {', 'void Host::GiveKeyboard(')
        self.assertIn('NoteActivationOffScreen(was_shown);', hide)
        self.assertIn('NoteActivationGone(key);', body(self.host, 'base::DictValue Host::CloseTab(', 'std::optional<base::DictValue> Host::CallTab('))
        self.assertIn('NoteActivationGone(state->key());', body(self.host, 'void Host::TabDestroyed(', 'void Host::ParentDestroying('))
        self.assertIn('} else if (method == "hideForExtension") {', self.host)
        self.assertIn('data.Set("extension", *extension);', self.tab_state)


class LegacyHostHiddenByExtensionTests(unittest.TestCase):
    def test_the_legacy_shell_subscribes_once_in_its_registry(self):
        host = (LINUX / 'ac_linux_host.cc').read_text()
        self.assertEqual(host.count('RegisterTabHiddenChangedCallback('), 1)
        registry = body(host, 'class HostRegistry : public BrowserCollectionObserver,', 'void EngineEvent(void*, const char* topic')
        self.assertIn('&HostRegistry::ReportHiddenByExtension, base::Unretained(this)', registry)
        self.assertIn('host->BindingForContents(contents)', registry)
        self.assertIn('base::CallbackListSubscription tab_hidden_subscription_;', registry)
        binding = body(host, 'TabBinding::TabBinding(ShellHostView* owner,', 'TabBinding::~TabBinding()')
        self.assertNotIn('RegisterTabHiddenChangedCallback', binding)


class PatchHiddenRuleTests(unittest.TestCase):
    def setUp(self):
        self.patch = (REPO / 'engine/patches/chromium-extension-tabs-hide.patch').read_text()

    def test_on_screen_is_the_host_flag_and_activation_only_without_one(self):
        self.assertNotIn('WebContentsObserver', self.patch)
        self.assertNotIn('GetVisibility()', self.patch)
        on_screen = body(self.patch, '+bool OnScreen(', '+void ShowActivatedTab(')
        self.assertIn('TabShownByHost::FromWebContents(contents)', on_screen)
        self.assertIn('+  return tab->IsActivated();', on_screen)
        self.assertIn('+  if (!tab || tab->IsPinned() || OnScreen(contents, tab)) {', self.patch)
        shown_by_host = body(self.patch, '+void ExtensionTabUtil::SetTabShownByHost(', '+base::CallbackListSubscription')
        self.assertIn('+  if (shown) {\n+    ShowTab(contents);', shown_by_host)

    def test_tabs_stay_hidden_across_an_update_a_reload_or_a_crash(self):
        unloaded = body(self.patch, '+  void OnExtensionUnloaded(', '+  void OnExtensionDisableReasonsChanged(')
        for reason in ('PROFILE_SHUTDOWN', 'UPDATE', 'TERMINATE'):
            self.assertIn(f'reason == UnloadedExtensionReason::{reason} ||', unloaded)
        self.assertIn('(reason == UnloadedExtensionReason::DISABLE &&\n'
                      '+         ExtensionPrefs::Get(profile_)->HasOnlyDisableReason(\n'
                      '+             extension->id(), disable_reason::DISABLE_RELOAD))) {\n'
                      '+      return;\n+    }\n'
                      '+    ExtensionTabUtil::ShowTabsHiddenBy(profile_, extension->id());', unloaded)
        loaded = body(self.patch, '+  void OnExtensionLoaded(', '+  void OnExtensionUnloaded(')
        self.assertIn('if (!MayHideTabs(*extension)) {', loaded)
        self.assertIn('+  void OnExtensionUninstalled(', self.patch)
        self.assertIn('mojom::APIPermissionID::kTab) ||', self.patch)

    def test_a_disable_or_blocklist_without_an_unload_shows_the_tabs(self):
        reasons = body(self.patch, '+  void OnExtensionDisableReasonsChanged(', '+  void OnExtensionPrefsUpdated(')
        self.assertIn('if (!disable_reasons.empty() &&\n'
                      '+        disable_reasons != DisableReasonSet{disable_reason::DISABLE_RELOAD}) {\n'
                      '+      ExtensionTabUtil::ShowTabsHiddenBy(profile_, extension_id);', reasons)
        updated = body(self.patch, '+  void OnExtensionPrefsUpdated(', '+  void OnExtensionPrefsWillBeDestroyed(')
        self.assertIn('blocklist_prefs::IsExtensionBlocklisted(extension_id,', updated)
        self.assertIn('ExtensionTabUtil::ShowTabsHiddenBy(profile_, extension_id);', updated)

    def test_losing_both_permissions_at_runtime_shows_the_tabs(self):
        updated = body(self.patch, '+  void OnExtensionPermissionsUpdated(', '+  void OnPermissionsManagerShutdown(')
        self.assertIn('if (!MayHideTabs(extension)) {\n'
                      '+      ExtensionTabUtil::ShowTabsHiddenBy(profile_, extension.id());', updated)

    def test_every_observation_ends_before_its_source_goes_away(self):
        restorer = body(self.patch, '+class HiddenTabsRestorer ', '+};')
        for observation, source in (('observation_', 'ExtensionRegistry'),
                                    ('prefs_observation_', 'ExtensionPrefs'),
                                    ('permissions_observation_', 'PermissionsManager')):
            self.assertIn(f'{observation}.Observe({source}::Get(profile));', restorer)
        shutdown = body(restorer, '+  void OnShutdown(ExtensionRegistry* registry) override {', '+ private:')
        for observation in ('observation_', 'prefs_observation_', 'permissions_observation_'):
            self.assertIn(f'+    {observation}.Reset();', shutdown)
        self.assertIn('OnExtensionPrefsWillBeDestroyed(ExtensionPrefs* prefs) override {\n'
                      '+    prefs_observation_.Reset();', restorer)
        self.assertIn('OnPermissionsManagerShutdown() override {\n'
                      '+    permissions_observation_.Reset();', restorer)

    def test_hide_and_show_reach_only_tabs_the_extension_may_see_and_hold_no_raw_pointer(self):
        with_ids = body(self.patch, '+TabsWithIds(', '+}  // namespace')
        self.assertIn('if (!window || !window->IsVisibleToTabsAPIForExtension(\n'
                      '+                       extension, /*include_dev_tools_windows=*/false)) {', with_ids)
        self.assertIn('found.push_back(contents->GetWeakPtr());', with_ids)
        self.assertNotIn('std::vector<content::WebContents*>', with_ids)
        hide = body(self.patch, '+ExtensionFunction::ResponseAction TabsHideFunction::Run() {', '+ExtensionFunction::ResponseAction TabsShowFunction::Run() {')
        self.assertIn('include_incognito_information(), extension());', hide)
        self.assertIn('if (contents && ExtensionTabUtil::HideTab(contents, extension_id())) {', hide)
        show = body(self.patch, '+ExtensionFunction::ResponseAction TabsShowFunction::Run() {', '+  return RespondNow(NoArguments());')
        self.assertIn('include_incognito_information(), extension());', show)
        self.assertIn('if (contents) {\n+      ExtensionTabUtil::ShowTab(contents.get());', show)

    def test_an_activation_waits_for_a_subscribed_host_for_at_most_a_second(self):
        run = body(self.patch, '+  if (params->update_properties.active.value_or(', '   return RespondNow(GetResult(original_contents));')
        self.assertIn('params->update_properties.selected.value_or(false))) {', run)
        self.assertIn('base::WrapRefCounted(this),\n+                            original_contents->GetWeakPtr(), tab_id);', run)
        self.assertIn('base::BindPostTaskToCurrentDefault(base::OnceClosure(respond))', run)
        self.assertIn('FROM_HERE, std::move(respond), base::Seconds(1));\n+      return RespondLater();', run)
        respond = body(self.patch, '+void TabsUpdateFunction::RespondAfterActivation(', '+  Respond(GetResult(contents.get()));')
        self.assertLess(respond.index('if (did_respond()) {'), respond.index('if (!contents) {'))
        request = body(self.patch, '+bool ExtensionTabUtil::RequestTabActivation(', '+base::CallbackListSubscription')
        self.assertIn('if (!contents || TabActivationRequestedCallbacks().empty()) {', request)
        self.assertIn('host && host->shown) {\n+    return false;', request)
        self.assertIn('if (done->data) {\n+              std::move(done->data).Run();', request)

    def test_a_restored_tab_is_hidden_again_for_its_extension_or_waits_for_it(self):
        hide = body(self.patch, '+ExtensionTabUtil::HideTabForExtension(', '+void ExtensionTabUtil::SetTabShownByHost(')
        self.assertLess(hide.index('if (!CanHideTab(contents)) {'), hide.index('registry->enabled_extensions().GetByID(extension_id)'))
        self.assertIn('return MayHideTabIn(*extension, contents) && HideTab(contents, extension_id)', hide)
        self.assertIn('registry->terminated_extensions().Contains(extension_id) ||', hide)
        self.assertIn('(!ExtensionSystem::Get(context)->is_ready() &&', hide)
        self.assertIn('PendingTabHide::CreateForWebContents(', hide)
        loaded = body(self.patch, '+  void OnExtensionLoaded(', '+  void OnExtensionUnloaded(')
        self.assertIn('ApplyPendingHides(profile_, *extension);', loaded)
        shown_by = body(self.patch, '+void ExtensionTabUtil::ShowTabsHiddenBy(', '+std::optional<ExtensionId> ExtensionTabUtil::GetTabHiddenBy(')
        self.assertIn('DropPendingHides(profile, WaitsFor(extension_id));', shown_by)
        show = body(self.patch, '+bool ExtensionTabUtil::ShowTab(', '+void ExtensionTabUtil::ShowTabsHiddenBy(')
        self.assertIn('contents->RemoveUserData(PendingTabHide::UserDataKey());', show)
        pending = body(self.patch, '+class PendingTabHide ', '+WEB_CONTENTS_USER_DATA_KEY_IMPL(PendingTabHide);')
        self.assertIn('RegisterDidActivate(', pending)
        self.assertIn('RegisterPinnedStateChanged(', pending)
        self.assertIn('ExtensionSystem::Get(profile)->ready().Post(', self.patch)

    def test_tabs_or_tab_hide_grants_the_api(self):
        for name in ('tabs.hide', 'tabs.show'):
            feature = body(self.patch, f'+  "{name}": [{{', '+  }],')
            self.assertIn('"dependencies": ["permission:tabHide"]', feature)
            self.assertIn('"dependencies": ["permission:tabs"]', feature)


if __name__ == '__main__':
    unittest.main()
