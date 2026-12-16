#include "ArdiaPiPClickMath.h"

#include <cassert>

using namespace ardia_pip_click;

int main() {
  const Press first{1, false, false, false};
  assert(LeavesVideoClick(first, 0));
  assert(LeavesVideoClick(first, 2.9));
  assert(!LeavesVideoClick(first, 3));
  assert(ReleaseOf(first, 0) == Release::Nothing);
  assert(ReleaseOf({3, false, false, false}, 0) == Release::Nothing);

  const Press second{2, false, false, true};
  assert(BacksToTab(second));
  assert(ReleaseOf(second, 0) == Release::BackToTab);
  assert(ReleaseOf(second, 2.9) == Release::BackToTab);
  assert(ReleaseOf(second, 3) == Release::Nothing);
  assert(!LeavesVideoClick(second, 0));

  assert(!BacksToTab({2, false, false, false}));
  assert(!BacksToTab({3, false, false, true}));
  assert(!BacksToTab({1, false, false, true}));
  assert(!BacksToTab({2, true, false, true}));
  assert(!BacksToTab({2, false, true, true}));

  const Press handle{1, true, true, false};
  assert(ReleaseOf(handle, 0) == Release::Unstash);
  assert(ReleaseOf(handle, 2.9) == Release::Unstash);
  assert(ReleaseOf(handle, 3) == Release::Nothing);
  assert(!LeavesVideoClick(handle, 0));
  assert(ReleaseOf({2, true, true, true}, 0) == Release::Unstash);

  assert(!LeavesVideoClick({1, false, true, false}, 0));
  assert(ReleaseOf({1, false, true, false}, 0) == Release::Nothing);

  assert(PassesDoubleClick({2, false, false, false}));
  assert(PassesDoubleClick({3, false, false, true}));
  assert(!PassesDoubleClick(second));
  assert(!PassesDoubleClick({2, true, true, false}));
  assert(!PassesDoubleClick(first));

  VideoClickMemory memory;
  NoteRelease(memory, 7, first, 0);
  assert(TakeVideoClick(memory, 7));
  assert(!TakeVideoClick(memory, 7));

  NoteRelease(memory, 7, first, 0);
  assert(!TakeVideoClick(memory, 8));
  assert(!TakeVideoClick(memory, 7));

  NoteRelease(memory, 7, first, 0);
  TakeVideoClick(memory, 7);
  const Press afterEdgeResize{2, false, false, TakeVideoClick(memory, 7)};
  assert(!BacksToTab(afterEdgeResize));
  assert(ReleaseOf(afterEdgeResize, 0) == Release::Nothing);

  NoteRelease(memory, 7, first, 0);
  NoteRelease(memory, 7, {1, false, false, false}, 3);
  assert(!TakeVideoClick(memory, 7));
  NoteRelease(memory, 7, first, 0);
  NoteRelease(memory, 7, handle, 0);
  assert(!TakeVideoClick(memory, 7));
  NoteRelease(memory, 7, first, 0);
  assert(!TakeVideoClick(memory, 0));
  return 0;
}
