#!/usr/bin/env python3
import pathlib
import unittest

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[2]
WIN = HERE / 'src/ardia/win'
DESKTOP = REPO / 'engine/ardiacore-desktop/src/ardia/desktop'


def method_body(source, signature):
    start = source.index(signature)
    return source[start:source.index('\n}\n', start)]


class WindowsApiV2Tests(unittest.TestCase):
    def setUp(self):
        self.api_header = (HERE / 'inputs/EngineApi.h').read_bytes()
        self.canonical_header = (REPO / 'crates/ardia-engine/include/ardia_engine_api.h').read_bytes()
        self.api = (WIN / 'api.cc').read_text()
        self.main = (WIN / 'main.cc').read_text()
        self.host = (WIN / 'host.cc').read_text()
        self.profile_ops = (WIN / 'profile_ops.cc').read_text()
        self.tab_calls = (WIN / 'tab_calls.cc').read_text()
        self.extension_view = (DESKTOP / 'ac_desktop_extension_view.cc').read_text()

    def test_windows_engine_api_header_matches_canonical_v2_abi(self):
        self.assertEqual(self.api_header, self.canonical_header)
        self.assertIn('kApiV1', self.api)
        self.assertIn('kApiV2', self.api)
        for fn in ('&PostTask', '&WatchFd', '&UnwatchFd', '&Display',
                   '&AttachWindow', '&DetachWindow', '&SetQuestionHandler',
                   '&SetDisplayDispatch'):
            self.assertIn(fn, self.api)
        start_app = method_body(self.main, 'bool StartApp(')
        self.assertIn('ARDIA_APP_ABI_VERSION_SYMBOL', start_app)
        self.assertIn('EngineApiV1()', start_app)
        self.assertIn('EngineApi()', start_app)

    def test_windows_host_wires_v2_ops_and_extension_views(self):
        call = method_body(self.host, 'void Host::Call(')
        for verb in ('"tab.op"', '"window.op"', '"engine.op"', '"profile.op"', '"tab.call"'):
            self.assertIn(verb, call)

        tab_op = method_body(self.host, 'void Host::DispatchTabOp(')
        self.assertLess(tab_op.index('extension_views_.find(key)'), tab_op.index('Find(key)'))
        self.assertIn('CallTabOp(', tab_op)

        ext_op = method_body(self.host, 'void Host::DispatchExtensionViewOp(')
        self.assertIn('op == "nativeView"', ext_op)
        self.assertIn('WindowOfNative(hosted.view->native_window())', ext_op)
        self.assertIn('op == "hasLiveFrame"', ext_op)

        window_op = method_body(self.host, 'void Host::DispatchWindowOp(')
        for op in ('"close"', '"setInternal"', '"setAutomation"', '"openExtensionView"'):
            self.assertIn(op, window_op)

        finish = method_body(self.host, 'void Host::FinishOpenExtensionView(')
        self.assertIn('DesktopExtensionView::Open(', finish)
        self.assertLess(finish.index('MakeBareExtensionView('), finish.index('view->ShowInactive()'))

        detach = method_body(self.host, 'void Host::DetachWindow(')
        self.assertLess(detach.index('CloseExtensionViewsOf(window)'), detach.index('for (auto& entry : hosted_)'))
        self.assertIn('extension_view_browsers_.erase(window)', detach)

        close_tab = method_body(self.host, 'base::DictValue Host::CloseTab(')
        self.assertLess(close_tab.index('extension_views_.erase(key)'), close_tab.index('core_.CloseTab('))

        closed = method_body(self.host, 'void Host::ExtensionViewClosed(')
        self.assertLess(closed.index('"windowClose"'), closed.index('extension_views_.erase(found)'))

        resized = method_body(self.host, 'void Host::ExtensionViewResized(')
        self.assertIn('"preferredSize"', resized)

        engine_op = method_body(self.host, 'void Host::DispatchEngineOp(')
        for op in ('"chromiumVersion"', '"keepAliveState"', '"readClipboardText"',
                   '"writeClipboardText"', '"askBeforeTerminating"', '"answerTerminate"'):
            self.assertIn(op, engine_op)

    def test_windows_profile_ops_routes_all_ops_through_desktop_layer(self):
        run_profile = method_body(self.profile_ops, 'void RunProfileOp(')
        self.assertNotIn('!= "loadComponentExtension"', run_profile)
        self.assertIn('options.service_call =', run_profile)
        self.assertIn('options.release_session =', run_profile)
        self.assertIn('DispatchDesktopProfileOp(', run_profile)

    def test_windows_tab_calls_keeps_v1_compat_and_adds_v2_tab_op(self):
        self.assertIn('bool CallTabMethod(', self.tab_calls)
        tab_op = method_body(self.tab_calls, 'bool CallTabOp(')
        self.assertIn('BuildTabCallHooks(false,', tab_op)
        self.assertIn('DispatchDesktopTabOp(', tab_op)
        self.assertNotIn('hooks.native_view', self.tab_calls)


if __name__ == '__main__':
    unittest.main()
