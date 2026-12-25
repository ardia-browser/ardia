#include "ardia/win/start_settled.h"

#include <atomic>
#include <chrono>
#include <future>
#include <iostream>
#include <thread>

namespace {

using ardia_win::StartSettled;

int failures = 0;

void Expect(bool held, const char* what) {
  std::cout << (held ? "PASS " : "FAIL ") << what << "\n";
  failures += !held;
}

struct File {
  int writes = 0;
  bool works = true;
  bool operator()() {
    ++writes;
    return works;
  }
};

void TheFirstOneWritesAndTheOtherFindsItDone() {
  StartSettled settled;
  File first, second;
  settled.Finish(std::ref(first));
  settled.Finish(std::ref(second));
  Expect(first.writes == 1 && second.writes == 0,
         "a quit after the start has settled, or the other way round, writes "
         "once");
}

void AQuitTriesAgainWhatTheWorkerCouldNotWrite() {
  StartSettled settled;
  File worker{.works = false}, quit;
  settled.Finish(std::ref(worker));
  settled.Finish(std::ref(quit));
  Expect(worker.writes == 1 && quit.writes == 1,
         "a quit writes after the worker's write failed");
}

void AQuitWaitsForAWriteThatIsUnderWay() {
  StartSettled settled;
  std::promise<void> begun, returned;
  std::atomic<bool> ended = false;
  bool too_early = false;
  std::thread worker([&] {
    settled.Finish([&] {
      begun.set_value();
      too_early = returned.get_future().wait_for(std::chrono::milliseconds(
                      300)) == std::future_status::ready;
      ended = true;
      return true;
    });
  });
  begun.get_future().wait();
  File quit;
  settled.Finish(std::ref(quit));
  const bool on_disk = ended;
  returned.set_value();
  worker.join();
  Expect(on_disk && !too_early, "a quit goes on only once the write has ended");
  Expect(quit.writes == 0, "and doesn't write a second time");
}

}

int main() {
  TheFirstOneWritesAndTheOtherFindsItDone();
  AQuitTriesAgainWhatTheWorkerCouldNotWrite();
  AQuitWaitsForAWriteThatIsUnderWay();
  return failures != 0;
}
