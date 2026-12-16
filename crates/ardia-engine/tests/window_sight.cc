#include "ArdiaWindowSight.h"

#include <cstdio>

using ardia_window_sight::Facts;
using ardia_window_sight::Seen;

static int failures = 0;
#define CHECK(cond)                                                \
  do {                                                             \
    if (!(cond)) {                                                 \
      std::printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);  \
      failures++;                                                  \
    }                                                              \
  } while (0)

static Facts OnScreenWindow() {
  Facts facts;
  facts.visible = true;
  facts.occlusionVisible = true;
  return facts;
}

static Facts FullScreenWindowUnderMissionControl() {
  Facts facts;
  facts.visible = true;
  facts.nativeFullScreen = true;
  facts.onActiveSpace = true;
  return facts;
}

int main() {
  CHECK(Seen(OnScreenWindow()));
  {
    Facts facts = OnScreenWindow();
    facts.visible = false;
    CHECK(!Seen(facts));
  }
  {
    Facts facts = OnScreenWindow();
    facts.miniaturized = true;
    CHECK(!Seen(facts));
  }
  {
    Facts facts;
    facts.visible = true;
    CHECK(!Seen(facts));
  }
  {
    Facts facts;
    facts.visible = true;
    facts.background = true;
    CHECK(Seen(facts));
  }
  CHECK(Seen(FullScreenWindowUnderMissionControl()));
  {
    Facts facts = FullScreenWindowUnderMissionControl();
    facts.onActiveSpace = false;
    CHECK(!Seen(facts));
  }
  {
    Facts facts = FullScreenWindowUnderMissionControl();
    facts.nativeFullScreen = false;
    CHECK(!Seen(facts));
  }
  {
    Facts facts = FullScreenWindowUnderMissionControl();
    facts.visible = false;
    CHECK(!Seen(facts));
  }
  {
    Facts facts = FullScreenWindowUnderMissionControl();
    facts.miniaturized = true;
    CHECK(!Seen(facts));
  }
  {
    Facts facts = FullScreenWindowUnderMissionControl();
    facts.occlusionVisible = true;
    CHECK(Seen(facts));
    facts.onActiveSpace = false;
    CHECK(Seen(facts));
  }
  if (failures) return 1;
  std::printf("window-sight: ok\n");
  return 0;
}
