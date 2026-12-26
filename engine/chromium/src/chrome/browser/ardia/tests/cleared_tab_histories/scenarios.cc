#include "chrome/browser/ardia/ac_tab_history_files.h"
#include "fake_base.h"

using namespace ardia;

namespace {

const base::FilePath kProfile = {"profile"};
const std::string kFolder = "profile/Ardia Tab History";
const std::string kFirst = kFolder + "/first";
const std::string kSecond = kFolder + "/second";
const std::string kMarker = "profile/Ardia Tab History Cleared";
const std::string kNote = "profile/Ardia Tab History Uncleared";

base::SequencedTaskRunner& Runner() {
  return *base::SequencedTaskRunner::GetCurrentDefault();
}

bool RunNext(std::deque<std::function<void()>>& queue) {
  if (queue.empty()) {
    return false;
  }
  auto next = std::move(queue.front());
  queue.pop_front();
  next();
  return true;
}

void Finish() {
  while (RunNext(Runner().replies) || RunNext(Runner().tasks)) {
  }
}

struct World {
  World() {
    base::g_disk = {};
    Runner().tasks.clear();
    Restart();
    Finish();
  }

  std::optional<std::string> Generation() const { return TabHistoryGeneration(kProfile); }

  static std::string OnDisk(const std::string& path) {
    auto found = base::g_disk.files.find(path);
    return found == base::g_disk.files.end() ? "" : found->second;
  }

  void Restart() {
    StopArdia();
    LoadTabHistoryGeneration(kProfile, base::TimeDelta());
  }

  void StopArdia() {
    while (RunNext(Runner().tasks)) {
    }
    clear_is_lost |= OldFileLeft() && OnDisk(kMarker) == marker_before && OnDisk(kNote) == note_before;
    leftover_is_forgotten |= OldFileLeft() && OnDisk(kNote).empty();
    Runner().replies.clear();
    Runner().delayed.clear();
    for (const auto& forget : base::g_forget_statics) {
      forget();
    }
  }

  void Clear() {
    kept.clear();
    clear_is_lost = leftover_is_forgotten = false;
    marker_before = OnDisk(kMarker);
    note_before = OnDisk(kNote);
    cleared_at = ++clock;
    ClearTabHistory(kProfile);
  }

  void Save() {
    ++clock;
    if (!Generation()) {
      return;
    }
    for (const std::string& path : {kFirst, kSecond}) {
      const std::string data = *Generation() + "|" + std::to_string(clock);
      Runner().tasks.push_back([this, path, data, before = cleared_at] {
        if (WriteTabHistory({path}, data) && before == cleared_at) {
          kept[path] = data;
        }
      });
    }
  }

  void Retry() {
    for (auto& [wait, task] : std::exchange(Runner().delayed, {})) {
      task();
    }
  }

  bool OldFileLeft(std::optional<std::string> counting = std::nullopt) const {
    return std::ranges::any_of(base::FilesIn({kFolder}), [&](const base::FilePath& path) {
      const std::string& data = base::g_disk.files.at(path.path);
      const size_t end = data.find('|');
      return std::stoi(data.substr(end + 1)) < cleared_at && (!counting || data.substr(0, end) == *counting);
    });
  }

  std::optional<std::string> Asked() const {
    std::optional<std::string> answer;
    AskTabHistoryGeneration(kProfile, [&answer](std::optional<std::string> generation) { answer = generation; });
    Finish();
    return answer;
  }

  void Check(const std::string& steps) const {
    for (const auto& [path, data] : kept) {
      if (OnDisk(path) != data || (Generation() && !data.starts_with(*Generation() + "|"))) {
        std::fprintf(stderr, "a new file was lost: %s\n", steps.c_str());
        assert(false);
      }
    }
    if (Generation() && OldFileLeft(Generation())) {
      std::fprintf(stderr, "a cleared file still counts: %s\n", steps.c_str());
      assert(false);
    }
  }

  void CheckAllGone(const std::string& steps) const {
    Check(steps);
    if (!Generation() || !Runner().delayed.empty() || OnDisk(kMarker) != *Generation() || !OnDisk(kNote).empty() || (OldFileLeft() && !leftover_is_forgotten)) {
      std::fprintf(stderr, "a clear wasn't finished: %s\n", steps.c_str());
      assert(false);
    }
  }

  std::map<std::string, std::string> kept;
  std::string marker_before;
  std::string note_before;
  int clock = 0;
  int cleared_at = 0;
  bool clear_is_lost = false;
  bool leftover_is_forgotten = false;
};

void Toggle(std::set<std::string>& held, const std::string& path) {
  if (!held.erase(path)) {
    held.insert(path);
  }
}

void EveryOrderOf(const std::string& possible, int length, bool overlapping) {
  size_t orders = 1;
  for (int i = 0; i < length; ++i) {
    orders *= possible.size();
  }
  for (size_t order = 0; order < orders; ++order) {
    World world;
    world.Save();
    Finish();
    std::string steps;
    size_t rest = order;
    for (int i = 0; i < length && !world.clear_is_lost; ++i, rest /= possible.size()) {
      const char step = possible[rest % possible.size()];
      steps += step;
      switch (step) {
        case 's': world.Save(); break;
        case 'c': world.Clear(); break;
        case 'r': world.Restart(); break;
        case 't': world.Retry(); break;
        case 'd': Toggle(base::g_disk.stuck, kFirst); break;
        case 'l': Toggle(base::g_disk.locked, kFirst); break;
        case 'm': Toggle(base::g_disk.stuck, kMarker); break;
        case 'n': Toggle(base::g_disk.stuck, kNote); break;
        case 'M': Toggle(base::g_disk.locked, kMarker); break;
        case 'N': Toggle(base::g_disk.locked, kNote); break;
        case 'w': RunNext(Runner().tasks); break;
        case 'a': RunNext(Runner().replies); break;
      }
      if (!overlapping) {
        Finish();
      }
      if (!world.clear_is_lost) {
        world.Check(steps);
      }
    }
    if (world.clear_is_lost) {
      continue;
    }
    Finish();
    world.Check(steps + " finished");
    base::g_disk.stuck.clear();
    base::g_disk.locked.clear();
    for (int tries = 0; tries < 3; ++tries) {
      world.Retry();
      Finish();
    }
    if (world.cleared_at > 0) {
      world.CheckAllGone(steps + " freed, tried again");
    }
    world.Restart();
    assert(!world.clear_is_lost);
    const std::optional<std::string> asked = world.Asked();
    assert(asked && asked == world.Generation());
    if (world.cleared_at > 0) {
      world.CheckAllGone(steps + " freed, restarted");
    }
  }
}

void AnUnfinishedClearNeverMakesAnOldMarkerCountAgain() {
  World world;
  base::g_disk.files = {{kMarker, "c1001"}, {kFirst, "c1001|0"}};
  base::g_disk.locked = {kMarker};
  world.Restart();
  Finish();
  assert(!world.Generation() && !world.Asked());
  base::g_disk.stuck = {kFirst};
  world.Clear();
  Finish();
  assert(!world.Generation());
  base::g_disk.locked.clear();
  world.Restart();
  Finish();
  assert(world.Generation() && world.Generation() != "c1001" && world.OldFileLeft() && !world.OldFileLeft(world.Generation()));
}

void AnEarlyQuestionOnlyGetsAFinishedClear() {
  for (const std::string& note : {"", "same", "other"}) {
    World world;
    base::g_disk.files = {{kMarker, "same"}, {kFirst, "same|0"}};
    if (!note.empty()) {
      base::g_disk.files[kNote] = note;
    }
    world.StopArdia();
    const std::optional<std::string> asked = world.Asked();
    assert(asked == (note == "other" ? std::nullopt : std::optional<std::string>("same")));
    world.Restart();
    Finish();
    assert(world.Generation() && (world.Generation() == "same") == (note != "other"));
  }
}

void NothingIsSavedUntilTheClearIsOnDisk() {
  World world;
  world.Save();
  Finish();
  base::g_disk.stuck = {kFirst, kMarker, kNote};
  world.Clear();
  Finish();
  world.Save();
  Finish();
  assert(!world.Generation() && world.kept.empty() && !base::g_disk.files.contains(kSecond));
  base::g_disk.stuck.clear();
  world.Retry();
  Finish();
  world.Save();
  Finish();
  assert(world.kept.size() == 2);
  base::g_disk.locked = {kFirst, kSecond};
  world.Restart();
  Finish();
  world.Check("a restart with unreadable files");
}

void AProfileThatCanNotBeLookedAtIsNotTakenForDeleted() {
  World world;
  world.Save();
  Finish();
  base::g_disk.stuck = {kFirst, kMarker};
  base::g_disk.locked = {kProfile.path};
  world.Clear();
  Finish();
  assert(!world.Generation() && Runner().delayed.size() == 1);
  base::g_disk.stuck.clear();
  base::g_disk.locked.clear();
  world.Retry();
  Finish();
  world.CheckAllGone("a profile that could not be looked at");
}

void ItWaitsLongerEachTimeAndANewerClearTakesOver() {
  World world;
  world.Save();
  Finish();
  base::g_disk.stuck.insert(kFirst);
  world.Clear();
  Finish();
  for (int wait : {1, 2, 4, 8}) {
    assert(Runner().delayed.size() == 1 && Runner().delayed[0].first == wait);
    world.Retry();
    Finish();
  }
  world.Clear();
  Finish();
  assert(Runner().delayed.size() == 2);
  world.Retry();
  Finish();
  assert(Runner().delayed.size() == 1 && Runner().delayed[0].first == 2);
}

void ADeletedProfileIsNotBroughtBack() {
  for (const std::string& stuck : {kFirst, kMarker}) {
    for (bool while_it_tries : {false, true}) {
      World world;
      world.Save();
      Finish();
      base::g_disk.files[kMarker] = "old";
      base::g_disk.stuck.insert(stuck);
      world.Clear();
      Finish();
      if (while_it_tries) {
        base::g_disk.profile_goes_after_a_look = true;
      } else {
        base::g_disk = {};
        base::g_disk.profile_exists = false;
      }
      for (int tries = 0; tries < 2; ++tries) {
        world.Retry();
        Finish();
      }
      assert(!base::g_disk.profile_exists && base::g_disk.files.empty() && Runner().delayed.empty());
    }
  }
}

}

int main() {
  EveryOrderOf("scrtdlmnMN", 5, false);
  EveryOrderOf("scrwadmn", 5, true);
  AnUnfinishedClearNeverMakesAnOldMarkerCountAgain();
  AnEarlyQuestionOnlyGetsAFinishedClear();
  NothingIsSavedUntilTheClearIsOnDisk();
  AProfileThatCanNotBeLookedAtIsNotTakenForDeleted();
  ItWaitsLongerEachTimeAndANewerClearTakesOver();
  ADeletedProfileIsNotBroughtBack();
  std::puts("cleared tab histories scenarios passed");
}
