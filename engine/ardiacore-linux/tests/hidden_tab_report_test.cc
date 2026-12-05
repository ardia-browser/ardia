#include <cstdio>
#include <optional>

#include "ardia/linux/ac_linux_hidden_tab_report.h"

namespace {

using ardiacore::linux_app::HiddenTabReport;

int failures = 0;

void Expect(bool condition, const char* what) {
  if (condition) return;
  std::printf("FAILED: %s\n", what);
  ++failures;
}

void ABoundTabReportsOnlyWhatTheAppDoesNotKnow() {
  HiddenTabReport report;
  Expect(!report.Change(false), "a shown tab bound for the first time sends nothing");
  Expect(report.Change(true) == std::optional<bool>(true), "hiding a tab sends hidden");
  Expect(!report.Change(true), "a second notice of the same hide sends nothing");
  Expect(report.Change(false) == std::optional<bool>(false), "showing it again sends shown");
  Expect(!report.Change(false), "a second notice of the same show sends nothing");
}

void ATabBoundWhileHiddenSaysSoAtOnce() {
  HiddenTabReport report;
  Expect(report.Change(true) == std::optional<bool>(true), "a tab already hidden when bound sends hidden");
  Expect(report.reported_hidden(), "the report remembers it sent hidden");
}

void NewContentsForAHiddenTabUnhideItInTheApp() {
  HiddenTabReport old_contents;
  old_contents.Change(true);
  HiddenTabReport new_contents;
  Expect(!new_contents.Change(false), "fresh contents alone would send nothing");
  new_contents.Continue(old_contents);
  Expect(new_contents.reported_hidden(), "the new contents take over what the app was told");
  Expect(new_contents.Change(false) == std::optional<bool>(false),
         "contents that lost the hidden state tell the app the tab is shown");
}

void NewContentsForAShownTabStaySilent() {
  HiddenTabReport old_contents;
  HiddenTabReport new_contents;
  new_contents.Continue(old_contents);
  Expect(!new_contents.Change(false), "a shown tab with new contents sends nothing");
}

}

int main() {
  ABoundTabReportsOnlyWhatTheAppDoesNotKnow();
  ATabBoundWhileHiddenSaysSoAtOnce();
  NewContentsForAHiddenTabUnhideItInTheApp();
  NewContentsForAShownTabStaySilent();
  if (failures) return 1;
  std::printf("ok\n");
  return 0;
}
