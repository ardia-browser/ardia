from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
PATCH = REPO / 'engine/patches/chromium-media-controls-pinch-width.patch'

FIXTURE = r"""
#include <cassert>

using LayoutUnit = float;
struct Rect { float x, width; float Width() const { return width; } };
struct PaintLayerScrollableArea { float width; float VisibleWidth() const { return width; } };
struct VisualViewport { float width; float VisibleWidth() const { return width; } };
struct Page { VisualViewport visual; VisualViewport& GetVisualViewport() { return visual; } };
struct LocalFrameView {
  PaintLayerScrollableArea* layout;
  PaintLayerScrollableArea* LayoutViewport() const { return layout; }
};

float PanelWidth(Rect media_rect, Page* page, LocalFrameView* page_view) {
  (void)page;
@WIDTH@
  const bool left_visible = media_rect.x < visible_width;
  const bool right_visible = media_rect.x + media_rect.width < visible_width;
  return left_visible && !right_visible ? visible_width - media_rect.x : media_rect.width;
}

int main() {
  PaintLayerScrollableArea layout{900};
  LocalFrameView view{&layout};
  Page unzoomed{{900}};
  Page pinched{{900 / 1.7f}};
  assert(PanelWidth({300, 559}, &unzoomed, &view) == 559);
  assert(PanelWidth({300, 559}, &pinched, &view) == 559);
  assert(PanelWidth({700, 559}, &unzoomed, &view) == 200);
  assert(PanelWidth({700, 559}, &pinched, &view) == 200);
  LocalFrameView detached{nullptr};
  assert(PanelWidth({300, 559}, &pinched, &detached) == 559);
}
"""


class MediaControlsPinchWidthTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which('clang++') or shutil.which('g++'), 'no C++ compiler')
    def test_a_pinch_leaves_the_controls_as_wide_as_the_video(self):
        added = [line[1:] for line in PATCH.read_text().splitlines()
                 if line.startswith('+') and not line.startswith(('+++', '+#include'))]
        with tempfile.TemporaryDirectory() as folder:
            source, program = Path(folder) / 'panel.cc', Path(folder) / 'panel'
            source.write_text(FIXTURE.replace('@WIDTH@', '\n'.join(added)))
            compiler = shutil.which('clang++') or shutil.which('g++')
            built = subprocess.run([compiler, '-std=c++20', '-Wall', '-Wextra', '-Werror', str(source), '-o', str(program)],
                                   capture_output=True, text=True, timeout=120)
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(program)], capture_output=True, text=True, timeout=60)
            self.assertEqual(ran.returncode, 0, ran.stderr)


if __name__ == '__main__':
    unittest.main()
