import pathlib
import tempfile
import unittest

from support import VALUES, compile_and_run, ROOT, LINUX


class IdleProfileTests(unittest.TestCase):
    def test_an_idle_profile_unloads_only_when_nothing_keeps_it(self):
        with tempfile.TemporaryDirectory(prefix='ardia-idle-profiles-') as directory:
            include = pathlib.Path(directory) / 'include'
            (include / 'base').mkdir(parents=True)
            (include / 'base/values.h').write_text(VALUES)
            output = compile_and_run(self, 'idle-profiles', [
                LINUX / 'ac_linux_idle_profiles.cc', ROOT / 'tests/fixtures/idle_profiles_scenarios.cc',
            ], extra_includes=[include])
        self.assertIn('idle profile scenarios passed', output)

    def test_an_untouched_page_that_asks_before_leaving_lets_its_profile_unload(self):
        with tempfile.TemporaryDirectory(prefix='ardia-idle-page-') as directory:
            include = pathlib.Path(directory)
            for name, source, start in (
                ('mac', ROOT.parent / 'core/src/ardia/core/ardiacore_engine_idle_profiles.mm', 'bool SleepsOrCanSleep('),
                ('linux', LINUX / 'ac_linux_idle_profile_engine.cc', 'bool LinuxTabSleepsOrCanSleep('),
            ):
                text = source.read_text()
                body = text[text.index(start):]
                (include / f'{name}_idle_page.inc').write_text(body[:body.index('\n}\n') + 3])
            output = compile_and_run(self, 'idle-page-sleep', [ROOT / 'tests/fixtures/idle_page_sleep_scenarios.cc'],
                                     extra_includes=[include])
        self.assertIn('idle page sleep scenarios passed', output)

    def test_the_host_routes_and_advertises_the_name_the_shell_gates_on(self):
        header = (LINUX / 'ac_linux_idle_profiles.h').read_text()
        host = (LINUX / 'ac_linux_host.cc').read_text()
        self.assertIn('inline constexpr char kLinuxUnloadIdleProfileCall[] = "profiles.unloadIdle";', header)
        self.assertIn('capabilities.Append(ardiacore::kLinuxUnloadIdleProfileCall);', host)
        route = host[host.index('if (name == ardiacore::kLinuxUnloadIdleProfileCall) {'):host.index('if (name == "profiles.loaded") {')]
        self.assertIn('UnloadLinuxIdleProfile(', route)
        self.assertIn('IdleProfileWindow(engine_profile)', route)


if __name__ == '__main__':
    unittest.main()
