#include "ardia/win/page_links_registration.h"

#include <cstdlib>

namespace {

void Expect(bool condition) {
  if (!condition) {
    std::abort();
  }
}

void TestConfigChangeDuringRegistration() {
  ardia_win::links::FrameScriptRegistration registration;
  const auto request = registration.Begin(1);
  Expect(request && *request == 1);
  Expect(!registration.Begin(2));
  Expect(!registration.NeedsRegistration(2));

  Expect(registration.Complete(*request, true, 2));
  Expect(registration.NeedsRegistration(2));
  const auto retry = registration.Begin(2);
  Expect(retry && *retry == 2);
  Expect(!registration.Complete(*retry, true, 2));
  Expect(!registration.NeedsRegistration(2));
}

void TestFailedRegistrationDoesNotClaimGeneration() {
  ardia_win::links::FrameScriptRegistration registration;
  const auto request = registration.Begin(7);
  Expect(request.has_value());
  Expect(!registration.Complete(*request, false, 7));
  Expect(registration.NeedsRegistration(7));
  const auto retry = registration.Begin(7);
  Expect(retry && *retry == 7);
  Expect(!registration.Complete(*retry, true, 7));
  Expect(!registration.NeedsRegistration(7));
}

void TestStaleFailedRegistrationRequestsLatestGeneration() {
  ardia_win::links::FrameScriptRegistration registration;
  const auto stale = registration.Begin(3);
  Expect(stale && *stale == 3);

  Expect(registration.Complete(*stale, false, 4));
  Expect(registration.NeedsRegistration(4));
  const auto latest = registration.Begin(4);
  Expect(latest && *latest == 4);
  Expect(!registration.Complete(*latest, true, 4));
  Expect(!registration.NeedsRegistration(4));
}

}

int main() {
  TestConfigChangeDuringRegistration();
  TestFailedRegistrationDoesNotClaimGeneration();
  TestStaleFailedRegistrationRequestsLatestGeneration();
}
