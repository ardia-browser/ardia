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
        send = body(self.host, 'void AppTabObserver::SendHiddenByExtension() {', 'void AppTabObserver::ContinueHiddenReport(')
        self.assertIn('if (key_.empty() || !web_contents()) {', send)
        self.assertIn('hidden_report_.Change(\n          extensions::ExtensionTabUtil::IsTabHidden(web_contents()))', send)
        self.assertIn('Send("hiddenByExtension", std::move(data));', send)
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

    @unittest.skipUnless((LINUX / 'ac_linux_host_shown.cc').exists(), 'the Linux NoteTabShownByHost definition comes with main (#6592)')
    def test_the_host_shown_note_reaches_the_extension_rule(self):
        shown = (LINUX / 'ac_linux_host_shown.cc').read_text()
        note = body(shown, 'void NoteTabShownByHost(', 'std::optional<bool> ShownByHost(')
        self.assertIn('extensions::ExtensionTabUtil::SetTabShownByHost(contents, shown);', note)

    def test_the_command_name_matches_the_engine_crate(self):
        commands = (REPO / 'crates/ardia-engine/src/commands.rs').read_text()
        self.assertIn('Self::ShowHiddenByExtension => "showHiddenByExtension",', commands)
        self.assertIn('#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]\npub enum TabCommand {', commands)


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

    def test_tabs_or_tab_hide_grants_the_api(self):
        for name in ('tabs.hide', 'tabs.show'):
            feature = body(self.patch, f'+  "{name}": [{{', '+  }],')
            self.assertIn('"dependencies": ["permission:tabHide"]', feature)
            self.assertIn('"dependencies": ["permission:tabs"]', feature)


if __name__ == '__main__':
    unittest.main()
