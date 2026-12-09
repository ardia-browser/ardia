#include "ardia/win/region_shape.h"

#include <cassert>
#include <iostream>
#include <set>
#include <vector>

namespace {

using namespace ardia_win::region_shape;

struct FakeGdi {
  using Region = int;

  int next = 1;
  std::set<int> live;
  int window_region = 0;
  int creates = 0;
  int empties = 0;
  int from_rows = 0;
  std::vector<Row> rows_seen;
  int subtracts = 0;
  int sets = 0;
  int clears = 0;
  int fail_create_at = 0;
  int fail_subtract_at = 0;
  bool fail_set = false;
  bool fail_clear = false;

  Region Make() {
    if (++creates == fail_create_at) {
      return 0;
    }
    live.insert(next);
    return next++;
  }

  Region Empty() {
    ++empties;
    return Make();
  }

  Region FromRows(int, int, int, int, const std::vector<Row>& rows) {
    ++from_rows;
    rows_seen = rows;
    return Make();
  }

  bool Subtract(Region region, Region cut) {
    if (++subtracts == fail_subtract_at) {
      return false;
    }
    return live.count(region) && live.count(cut);
  }

  void Discard(Region region) { live.erase(region); }

  bool Set(Region region) {
    ++sets;
    if (region == 0) {
      window_region = 0;
      return true;
    }
    if (fail_set || !live.count(region)) {
      return false;
    }
    live.erase(region);
    window_region = region;
    return true;
  }

  bool Clear() {
    ++clears;
    if (fail_clear) {
      return false;
    }
    window_region = 0;
    return true;
  }
};

std::vector<Cut> Cuts(int count) {
  std::vector<Cut> cuts;
  for (int index = 0; index < count; ++index) {
    cuts.push_back({10 + index * 20, 10, 30 + index * 20, 30, 4});
  }
  return cuts;
}

bool InsideCircle(int radius, int column, int row) {
  const double dx = radius - (column + 0.5);
  const double dy = radius - (row + 0.5);
  return dx * dx + dy * dy <= static_cast<double>(radius) * radius;
}

void TestEveryCornerPixelFollowsTheCircle() {
  for (int radius = 1; radius <= 40; ++radius) {
    for (int row = 0; row < radius; ++row) {
      const int inset = RowInset(radius, row);
      for (int column = 0; column < radius; ++column) {
        assert((column >= inset) == InsideCircle(radius, column, row));
      }
    }
  }
}

void TestInsetsNeverGrowTowardTheStraightEdge() {
  for (int radius = 1; radius <= 40; ++radius) {
    for (int row = 1; row < radius; ++row) {
      assert(RowInset(radius, row) <= RowInset(radius, row - 1));
    }
    assert(RowInset(radius, radius - 1) == 0);
  }
}

void TestTheRadiusFitsTheShape() {
  assert(FittedRadius(100, 40, 12) == 12);
  assert(FittedRadius(100, 10, 12) == 5);
  assert(FittedRadius(0, 10, 12) == 0);
  assert(FittedRadius(10, 10, 0) == 0);
  assert(FittedRadius(10, 10, -3) == 0);
}

void TestRowsAreSymmetricAndStayInsideTheBounds() {
  const std::vector<Row> rows = RoundedRows(10, 20, 110, 80, 12);
  assert(rows.size() == 25);
  for (size_t index = 0; index < rows.size(); ++index) {
    const Row& row = rows[index];
    const Row& mirror = rows[rows.size() - 1 - index];
    assert(row.left >= 10 && row.right <= 110);
    assert(row.top >= 20 && row.bottom <= 80);
    assert(row.left - 10 == 110 - row.right);
    assert(row.left == mirror.left && row.right == mirror.right);
    assert(row.top - 20 == 80 - mirror.bottom);
  }
  assert(rows.front().top == 20);
  assert(rows.back().bottom == 80);
  assert((rows[12] == Row{10, 32, 110, 68}));
}

void TestRowsCoverTheShapeWithoutGaps() {
  const std::vector<Row> rows = RoundedRows(0, 0, 30, 30, 15);
  int next = 0;
  for (const Row& row : rows) {
    assert(row.top == next);
    assert(row.bottom > row.top);
    next = row.bottom;
  }
  assert(next == 30);
}

void TestSquareAndEmptyShapes() {
  assert((RoundedRows(1, 2, 9, 7, 0) == std::vector<Row>{{1, 2, 9, 7}}));
  assert(RoundedRows(5, 5, 5, 9, 4).empty());
  assert(RoundedRows(5, 9, 8, 9, 4).empty());
}

void TestAShapeWithNothingToCutLeavesThePageWhole() {
  FakeGdi gdi;
  assert(Apply(gdi, 800, 600, 0, {}));
  assert(gdi.creates == 0);
  assert(gdi.clears == 1);
  assert(gdi.window_region == 0);
}

void TestAnUncutPageWindowThatStaysCutIsReported() {
  FakeGdi gdi;
  gdi.fail_clear = true;
  assert(!Apply(gdi, 800, 600, 0, {}));
}

void TestAShapeIsHandedToTheWindowOnceAndNothingIsLeftOver() {
  FakeGdi gdi;
  assert(Apply(gdi, 800, 600, 12, Cuts(3)));
  assert(gdi.creates == 4);
  assert(gdi.sets == 1);
  assert(gdi.window_region != 0);
  assert(gdi.live.empty());
}

void TestARegionTheWindowRefusesIsDeletedAndThePageLeftWhole() {
  FakeGdi gdi;
  assert(Apply(gdi, 800, 600, 12, Cuts(2)));
  assert(gdi.window_region != 0);
  gdi.fail_set = true;
  assert(!Apply(gdi, 800, 600, 12, Cuts(2)));
  assert(gdi.live.empty());
  assert(gdi.window_region == 0);
}

void TestAThousandRefusedPlacementsLeakNoRegion() {
  FakeGdi gdi;
  gdi.fail_set = true;
  for (int placement = 0; placement < 1000; ++placement) {
    assert(!Apply(gdi, 800, 600, 12, Cuts(2)));
    assert(gdi.live.empty());
  }
  assert(gdi.window_region == 0);
}

void TestAFailedBaseRegionIsReportedAndTheStaleShapeDropped() {
  FakeGdi gdi;
  assert(Apply(gdi, 800, 600, 12, Cuts(2)));
  assert(gdi.window_region != 0);
  gdi.fail_create_at = gdi.creates + 1;
  assert(!Apply(gdi, 800, 600, 12, Cuts(2)));
  assert(gdi.live.empty());
  assert(gdi.window_region == 0);
}

void TestAFailedCutNeverReachesTheWindowHalfMade() {
  for (int failing = 1; failing <= 4; ++failing) {
    FakeGdi gdi;
    gdi.fail_create_at = failing;
    assert(!Apply(gdi, 800, 600, 12, Cuts(3)));
    assert(gdi.creates == failing);
    assert(gdi.live.empty());
    assert(gdi.window_region == 0);
    assert(gdi.sets == 0);
  }
}

void TestAFailedCombineNeverReachesTheWindowHalfCut() {
  for (int failing = 1; failing <= 3; ++failing) {
    FakeGdi gdi;
    gdi.fail_subtract_at = failing;
    assert(!Apply(gdi, 800, 600, 12, Cuts(3)));
    assert(gdi.live.empty());
    assert(gdi.window_region == 0);
    assert(gdi.sets == 0);
  }
}

void TestARoundedRegionIsHandedToGdiRowByRow() {
  FakeGdi gdi;
  const int region = RoundedRegion(gdi, 10, 20, 110, 80, 12);
  assert(region != 0);
  assert(gdi.from_rows == 1);
  assert(gdi.empties == 0);
  assert(gdi.rows_seen == RoundedRows(10, 20, 110, 80, 12));
}

void TestAnEmptyRectangleIsAnEmptyRegion() {
  FakeGdi gdi;
  assert(RoundedRegion(gdi, 5, 5, 5, 9, 4) != 0);
  assert(gdi.empties == 1);
  assert(gdi.from_rows == 0);
}

void TestARoundedRegionGdiRefusesIsNotReplacedByASquareOne() {
  FakeGdi gdi;
  gdi.fail_create_at = 1;
  assert(RoundedRegion(gdi, 0, 0, 100, 80, 12) == 0);
  assert(gdi.creates == 1);
  assert(gdi.live.empty());
}

}

int main() {
  TestEveryCornerPixelFollowsTheCircle();
  TestInsetsNeverGrowTowardTheStraightEdge();
  TestTheRadiusFitsTheShape();
  TestRowsAreSymmetricAndStayInsideTheBounds();
  TestRowsCoverTheShapeWithoutGaps();
  TestSquareAndEmptyShapes();
  TestAShapeWithNothingToCutLeavesThePageWhole();
  TestAnUncutPageWindowThatStaysCutIsReported();
  TestAShapeIsHandedToTheWindowOnceAndNothingIsLeftOver();
  TestARegionTheWindowRefusesIsDeletedAndThePageLeftWhole();
  TestAThousandRefusedPlacementsLeakNoRegion();
  TestAFailedBaseRegionIsReportedAndTheStaleShapeDropped();
  TestAFailedCutNeverReachesTheWindowHalfMade();
  TestAFailedCombineNeverReachesTheWindowHalfCut();
  TestARoundedRegionIsHandedToGdiRowByRow();
  TestAnEmptyRectangleIsAnEmptyRegion();
  TestARoundedRegionGdiRefusesIsNotReplacedByASquareOne();
  std::cout << "region_shape_test: all assertions passed\n";
  return 0;
}
