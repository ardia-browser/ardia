#include <cassert>

enum AddTabTypes { ADD_INHERIT_OPENER = 1, ADD_PINNED = 2 };

struct Params {
  bool from_tabs_create = false;
  int tabstrip_opener = 0;
  int tabstrip_add_types = ADD_PINNED;
};

int Offer(bool extension, int opener) {
  Params navigate_params;
  if (extension) {
    Params options;
    @@CREATE@@
    options.tabstrip_opener = opener;
    const auto& params = options;
    @@TRANSFER@@
  }
  auto* params = &navigate_params;
  @@INHERIT@@
  assert(params->tabstrip_add_types & ADD_PINNED);
  constexpr int selected = 2;
  return (params->tabstrip_add_types & ADD_INHERIT_OPENER)
             ? selected
             : params->tabstrip_opener;
}

int main() {
  assert(Offer(false, 0) == 2);
  assert(Offer(true, 0) == 0);
  assert(Offer(true, 3) == 3);
}
