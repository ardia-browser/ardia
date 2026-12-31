#pragma once
namespace ui {
enum PageTransition { PAGE_TRANSITION_TYPED = 1, PAGE_TRANSITION_FROM_ADDRESS_BAR = 2, PAGE_TRANSITION_AUTO_TOPLEVEL = 4 };
inline PageTransition PageTransitionFromInt(int v) { return static_cast<PageTransition>(v); }
}
