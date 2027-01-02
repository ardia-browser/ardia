#include <cstdlib>
#include <iostream>

#define CHECK(condition) \
  if (!(condition)) std::abort()

namespace views {
class Widget;
}

namespace gfx {
struct NativeWindow {};
struct NativeView {
  views::Widget* widget = nullptr;
  explicit operator bool() const { return widget != nullptr; }
};
}

namespace features {
constexpr int kTabModalUsesDesktopWidget = 0;
}

namespace base {
struct FeatureList {
  static bool IsEnabled(int) { return false; }
};
template <typename T>
T* WrapUnique(T* value) {
  return value;
}
}

namespace views {
class Widget {
 public:
  gfx::NativeView GetNativeView() { return {this}; }
  int level = 0;
};

struct DialogDelegate {
  void set_use_desktop_widget_override(bool) {}
  static Widget* CreateDialogWidget(DialogDelegate*, gfx::NativeWindow, gfx::NativeView parent) {
    static Widget dialog;
    dialog.level = parent.widget->level;
    return &dialog;
  }
};
}

struct DialogHost {
  gfx::NativeView GetHostView() const {
    if (!widget) return {};
    widget->level = window_level;
    return {widget};
  }
  views::Widget* widget = nullptr;
  int window_level = 0;
};

struct TabInterface;

struct BrowserWindowInterface {
  DialogHost* GetWebContentsModalDialogHostForTab(TabInterface*) { return dialog_host; }
  DialogHost* dialog_host = nullptr;
};

struct TabInterface {
  BrowserWindowInterface* GetBrowserWindowInterface() { return &browser; }
  BrowserWindowInterface browser;
};

struct TabDialogManager {
  views::Widget* GetHostWidget() { return host_widget; }
  views::Widget* CreateTabScopedDialog(views::DialogDelegate* delegate);
  views::Widget* host_widget = nullptr;
  TabInterface* tab_interface_ = nullptr;
};

#include "create_tab_scoped_dialog.inc"

namespace {

int failures = 0;

void Expect(int level, int wanted, const char* what) {
  if (level == wanted) return;
  ++failures;
  std::cerr << what << ": the dialog opened at level " << level << ", not " << wanted << "\n";
}

int Open(int widget_level, int window_level, bool has_dialog_host, bool has_view) {
  views::Widget window;
  window.level = widget_level;
  DialogHost host{has_view ? &window : nullptr, window_level};
  TabInterface tab;
  tab.browser.dialog_host = has_dialog_host ? &host : nullptr;
  TabDialogManager manager{&window, &tab};
  views::DialogDelegate delegate;
  return manager.CreateTabScopedDialog(&delegate)->level;
}

}

int main() {
  constexpr int kNormal = 0;
  constexpr int kFloating = 3;
  Expect(Open(kNormal, kFloating, true, true), kFloating, "window raised after it was made");
  Expect(Open(kFloating, kNormal, true, true), kNormal, "window no longer kept on top");
  Expect(Open(kNormal, kNormal, true, true), kNormal, "normal window");
  Expect(Open(kNormal, kNormal, false, false), kNormal, "no dialog host");
  Expect(Open(kNormal, kNormal, true, false), kNormal, "dialog host without a window");
  return failures == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
