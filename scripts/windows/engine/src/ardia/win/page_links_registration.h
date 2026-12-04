#ifndef ARDIA_WIN_PAGE_LINKS_REGISTRATION_H_
#define ARDIA_WIN_PAGE_LINKS_REGISTRATION_H_

#include <optional>

namespace ardia_win::links {

class FrameScriptRegistration {
 public:
  std::optional<int> Begin(int generation) {
    if (in_flight_) {
      return std::nullopt;
    }
    in_flight_ = generation;
    return generation;
  }

  bool Complete(int generation, bool succeeded, int current_generation) {
    if (!in_flight_ || *in_flight_ != generation) {
      return false;
    }
    in_flight_.reset();
    if (succeeded) {
      installed_ = generation;
    }
    return generation != current_generation;
  }

  bool NeedsRegistration(int current_generation) const {
    return !in_flight_ &&
           (!installed_ || *installed_ != current_generation);
  }

 private:
  std::optional<int> in_flight_;
  std::optional<int> installed_;
};

}

#endif
