import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from support import ROOT, SOURCE, LINUX


class MouseGesturesTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory(prefix='ardia-mouse-gestures-')
        cls.binary = Path(cls.directory.name) / 'mouse-gestures'
        subprocess.run(
            [os.environ.get('CXX', 'c++'), '-std=c++20', '-Wall', '-Wextra', '-Werror', '-g',
             '-fsanitize=address,undefined', '-fno-omit-frame-pointer',
             '-I', str(SOURCE), str(ROOT / 'tests/mouse_gestures_test.cc'),
             '-o', str(cls.binary)],
            check=True, text=True, timeout=120)

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    def test_the_relay_only_asks_for_a_clean_right_press_and_holds_it_until_the_app_answers(self):
        subprocess.run(
            [str(self.binary)], check=True, text=True, timeout=30,
            env={**os.environ, 'UBSAN_OPTIONS': 'halt_on_error=1'})

    def test_the_host_watches_the_right_button_and_asks_the_app_about_it(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        self.assertIn('WatchMouseGestures(true);', host)
        self.assertIn('WatchMouseGestures(false);', host)
        self.assertIn('AddPreTargetHandler(&mouse_gestures_handler_,\n'
                      '                               ui::EventTarget::Priority::kSystem);', host)
        offer = host[host.index('void OfferMouseGesture('):host.index('bool TakesOpenUrls() const')]
        self.assertIn('asked.Set("question", "mouseGesture");', offer)
        self.assertIn('asked.Set("tab", key);', offer)
        self.assertIn('payload.Set("phase", GesturePhaseName(phase));', offer)
        self.assertIn('event->StopPropagation();', offer)
        replay = host[host.index('static void ReplayRightClick('):host.index('void OfferMouseGesture(')]
        self.assertIn('widget->ForwardMouseEvent(click);', replay)
        self.assertIn('blink::WebPointerProperties::Button::kRight', replay)
        self.assertLess(replay.index('blink::WebInputEvent::Type::kMouseDown'),
                        replay.index('blink::WebInputEvent::Type::kMouseUp'))
        self.assertLess(offer.index('const GesturePhase phase = mouse_gestures_.PhaseFor(input);'),
                        offer.index('const GestureVerdict verdict = mouse_gestures_.Note(phase, answer);'))
        self.assertLess(offer.index('const GestureVerdict verdict = mouse_gestures_.Note(phase, answer);'),
                        offer.index('event->StopPropagation();'))
        self.assertLess(offer.index('event->StopPropagation();'),
                        offer.index('ReplayRightClick(contents, page_point, screen_point);'))
        self.assertIn('input.synthesized = (flags & ui::EF_IS_SYNTHESIZED) != 0;', offer)
        self.assertIn('type == ui::EventType::kMousePressed', offer)
        self.assertIn('(changed & ui::EF_RIGHT_MOUSE_BUTTON) != 0', offer)
        self.assertIn('(flags & ui::EF_RIGHT_MOUSE_BUTTON) != 0', offer)

    def test_the_core_is_built(self):
        self.assertIn('"ac_linux_mouse_gestures.h"', (LINUX / 'BUILD.gn').read_text())


if __name__ == '__main__':
    unittest.main()
