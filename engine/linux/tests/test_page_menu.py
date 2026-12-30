import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from support import REPO, ROOT

PATCHES = ROOT.parent / 'patches'
PATCH = PATCHES / 'chromium-linux-page-menu.patch'


class PageMenuTests(unittest.TestCase):
    def test_page_menu_uses_the_panel_layout_without_changing_other_menus(self):
        steps = [line.split() for line in (PATCHES / 'series').read_text().splitlines() if PATCH.name in line]
        self.assertEqual(steps, [['chromium', PATCH.name, 'linux']])
        patch = PATCH.read_text()
        files = {Path(name).name: '\n'.join(line[1:] for line in diff.splitlines() if line.startswith('+'))
                 for name, diff in re.findall(r'^\+\+\+ b/(.*?)\n(.*?)(?=^--- a/|\Z)', patch, re.M | re.S)}
        self.assertIn('MenuConfig::UsePageStyle(menu_view.get())', files['toolkit_delegate_views.cc'])
        self.assertIn('MenuConfig::ForMenu(this).item_highlight_inset', files['menu_item_view.cc'])
        self.assertIn('+  const auto& config = MenuConfig::ForMenu(this);\n'
                      '   if (type_ == Type::kHighlighted || is_alerted_ ||', patch)
        for field in ['item_horizontal_border_padding', 'minimum_text_item_height', 'item_vertical_margin']:
            self.assertRegex(patch, rf'\+  const MenuConfig& config = MenuConfig::ForMenu\(this\);[^@]*config\.{field}')
        container = files['menu_scroll_view_container.cc']
        lookup = 'MenuConfig::ForMenu(content_view_->GetMenuItem())'
        self.assertIn(f'{lookup}.CornerRadiusForMenu', container)
        self.assertEqual(container.count(lookup), 3)
        self.assertIn('const MenuConfig& menu_config = MenuConfig::ForMenu(item);', files['menu_controller.cc'])
        self.assertEqual(files['menu_separator.cc'].count('MenuConfig::ForMenu(menu_item)'), 2)
        self.assertNotRegex(patch, r'(?m)^[+-].*(?:ExecuteCommand|RunMenuAt|GetAccelerator|IsCommandEnabled)')
        panel = (REPO / 'crates/theme/src/layout.rs').read_text().split('pub mod panel {')[1].split('\n}')[0]
        radius = (REPO / 'crates/theme/src/tokens/radius.rs').read_text()
        tokens = dict(re.findall(r'pub const (\w+): f32 = (\d+)\.0?;', panel + radius))
        code = '\n'.join(line for line in files['menu_config.cc'].splitlines() if not line.startswith('#include'))
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / 'page_menu'
            subprocess.run([os.environ.get('CXX', 'c++'), '-std=c++20', '-Wall', '-Wextra', '-Werror',
                            '-x', 'c++', '-', '-o', binary], input=FIXTURE + code + CHECKS.format(**tokens),
                           text=True, check=True, timeout=60)
            subprocess.run([binary], check=True, timeout=10)


FIXTURE = r"""
#include <cassert>
#include <initializer_list>
#include <optional>
#define DEFINE_UI_CLASS_PROPERTY_KEY(type, key, value) constexpr type key = value;
namespace base {
template<typename T> struct NoDestructor { T value; const T& operator*() const { return value; } };
}
struct MenuItemView {
  MenuItemView* parent = nullptr;
  bool page = false;
  const MenuItemView* GetRootMenuItem() const { return parent ? parent->GetRootMenuItem() : this; }
  void SetProperty(bool, bool value) { page = value; }
  bool GetProperty(bool) const { return page; }
};
struct MenuConfig {
  int item_horizontal_padding = 8, item_horizontal_border_padding = 12, item_vertical_margin = 6;
  int minimum_text_item_height = 0, corner_radius = 0, item_corner_radius = 0, item_highlight_inset = 0;
  int separator_height = 17, separator_horizontal_border_padding = 0, nonrounded_menu_vertical_border_size = 4;
  std::optional<int> rounded_menu_vertical_border_size;
  static const MenuConfig& instance() { static MenuConfig defaults; return defaults; }
  static void UsePageStyle(MenuItemView* menu);
  static const MenuConfig& ForMenu(const MenuItemView* item);
};
"""

CHECKS = r"""
int main() {{
  MenuItemView root, other, child{{&root}}, nested{{&child}};
  const auto& fallback = MenuConfig::instance();
  assert(&MenuConfig::ForMenu(&child) == &fallback);
  MenuConfig::UsePageStyle(&root);
  const auto& page = MenuConfig::ForMenu(&root);
  MenuItemView rebuilt{{&root}};
  for (auto* item : {{&child, &nested, &rebuilt}}) {{
    assert(&MenuConfig::ForMenu(item) == &page);
  }}
  assert(&MenuConfig::ForMenu(&other) == &fallback);
  assert(&MenuConfig::ForMenu(nullptr) == &fallback);
  assert(fallback.item_highlight_inset == 0);
  assert(page.corner_radius == {CARD});
  assert(page.item_highlight_inset == {ROW_INSET});
  assert(page.item_corner_radius == {CARD} - {ROW_INSET});
  assert(page.item_horizontal_border_padding + page.item_horizontal_padding == {INSET});
  assert(page.minimum_text_item_height == {ROW_HEIGHT});
  assert(page.separator_height == 2 * {SEPARATOR_GAP} + 1);
  assert(page.separator_horizontal_border_padding == {INSET});
  assert(page.rounded_menu_vertical_border_size == {INSET} - ({ROW_HEIGHT} - {ICON_SLOT}) / 2);
  assert(page.nonrounded_menu_vertical_border_size == page.rounded_menu_vertical_border_size);
}}
"""
