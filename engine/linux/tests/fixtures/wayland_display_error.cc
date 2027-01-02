#include <cassert>
#include <cerrno>
#include <cstdio>
#include <optional>
#include <string>
#include <utility>

struct WaylandEventWatcher {
  struct Shutdown {
    bool pending;
    bool stopped = false;
    int calls = 0;
    bool is_null() const { return !pending; }
    void Run() && {
      assert(stopped && pending);
      pending = false;
      ++calls;
    }
  };

  int display_ = 0;
  Shutdown shutdown_cb_{false};
  std::optional<std::string> log;
  std::string recorded;

  int wl_display_get_error(int display) { return display; }
  std::optional<std::string>& GetErrorLog() { return log; }
  std::string GetWaylandProtocolError(int error, int) {
    return std::to_string(error);
  }
  void RecordCrashKeys(const std::string& message) { recorded = message; }
  void StopProcessingEvents() { shutdown_cb_.stopped = true; }
  void WlDisplayCheckForErrors();
};

#include "display_error.inc"

int main() {
  for (int error : {0, EPROTO, EINVAL, ENOMEM, EPIPE, ECONNRESET}) {
    for (bool installed : {false, true}) {
      for (bool logged : {false, true}) {
        WaylandEventWatcher watcher;
        watcher.shutdown_cb_.pending = installed;
        if (logged)
          watcher.log = "rejected";
        watcher.display_ = error;
        watcher.WlDisplayCheckForErrors();
        assert(watcher.shutdown_cb_.stopped == (error != 0));
        assert(watcher.recorded == (!error ? "" : logged ? "rejected" : std::to_string(error)));
        watcher.WlDisplayCheckForErrors();
        assert(watcher.shutdown_cb_.calls == (installed && error ? 1 : 0));
      }
    }
  }
  puts("ok");
}
