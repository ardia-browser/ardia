#ifndef ARDIA_LINUX_AC_LINUX_ACTIVATION_WAITS_H_
#define ARDIA_LINUX_AC_LINUX_ACTIVATION_WAITS_H_

#include <cstdint>
#include <map>
#include <set>
#include <string>
#include <utility>
#include <vector>

namespace ardiacore::linux_app {

inline constexpr char kActivationRequestedEvent[] = "activationRequested";

template <typename Done>
class ActivationWaits {
 public:
  uint64_t Add(std::string key,
               uint64_t window,
               std::set<std::string> shown_before,
               Done done) {
    shown_before.erase(key);
    const uint64_t id = ++last_id_;
    Wait& wait = waits_[id];
    wait.key = std::move(key);
    wait.window = window;
    wait.shown_before = std::move(shown_before);
    wait.done = std::move(done);
    return id;
  }

  std::vector<uint64_t> NoteShown(const std::string& key, uint64_t window) {
    std::vector<uint64_t> settle;
    for (auto& [id, wait] : waits_) {
      if (wait.key == key) {
        wait.on_screen = true;
        if (window != wait.window) {
          wait.shown_before.clear();
        }
        if (!wait.shown_before.empty() && !wait.settling) {
          wait.settling = true;
          settle.push_back(id);
        }
      } else if (window != wait.window) {
        wait.shown_before.erase(key);
      }
    }
    return settle;
  }

  void NoteOffScreen(const std::string& key) {
    for (auto& [id, wait] : waits_) {
      if (wait.key == key) {
        wait.on_screen = false;
        wait.settling = false;
      } else {
        wait.shown_before.erase(key);
      }
    }
  }

  void NoteGone(const std::string& key) {
    for (auto& [id, wait] : waits_) {
      if (wait.key == key) {
        wait.gone = true;
      } else {
        wait.shown_before.erase(key);
      }
    }
  }

  void Settle(uint64_t id) {
    auto found = waits_.find(id);
    if (found != waits_.end() && found->second.on_screen) {
      found->second.shown_before.clear();
    }
  }

  std::vector<Done> TakeReady() {
    std::vector<Done> ready;
    for (auto it = waits_.begin(); it != waits_.end();) {
      const Wait& wait = it->second;
      if (wait.gone || (wait.on_screen && wait.shown_before.empty())) {
        ready.push_back(std::move(it->second.done));
        it = waits_.erase(it);
      } else {
        ++it;
      }
    }
    return ready;
  }

  std::vector<Done> TakeAll() {
    std::vector<Done> all;
    for (auto& [id, wait] : waits_) {
      all.push_back(std::move(wait.done));
    }
    waits_.clear();
    return all;
  }

  size_t size() const { return waits_.size(); }

 private:
  struct Wait {
    std::string key;
    uint64_t window = 0;
    std::set<std::string> shown_before;
    bool on_screen = false;
    bool gone = false;
    bool settling = false;
    Done done;
  };

  uint64_t last_id_ = 0;
  std::map<uint64_t, Wait> waits_;
};

}

#endif
