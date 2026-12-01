#include <cmath>
#include <cstdio>
#include <limits>
#include <optional>
#include <string>
#include <vector>

#include "chrome/browser/ardia/ac_cli_token_grants.h"

namespace {

int g_failures = 0;

void Expect(bool condition, const char* what) {
  if (!condition) {
    std::printf("FAIL: %s\n", what);
    ++g_failures;
  }
}

std::string Token(int n) {
  return "token-" + std::to_string(n) + "-abcdefghijklmnopqrstuvwxyz";
}

void AGrantedTokenIsAcceptedOnlyWhileItsApprovalLasts() {
  ardia::TokenGrants grants;
  std::optional<std::string> token =
      grants.Issue("k-approval", 130.0, 100.0, Token(1));
  Expect(token == Token(1), "a timed approval gets its own token");
  Expect(grants.GrantFor(Token(1), 129.9) == std::string("k-approval"),
         "the token names its approval before the deadline");
  Expect(!grants.GrantFor(Token(1), 130.0),
         "the token stops at the deadline, not a moment after");
  Expect(!grants.GrantFor(Token(2), 110.0), "an unknown token names nothing");
  Expect(!grants.GrantFor("", 110.0), "an empty token names nothing");
  Expect(!grants.GrantFor(Token(1).substr(0, 10), 110.0),
         "a prefix of a token names nothing");
  std::vector<std::string> expired = grants.TakeExpired(130.0);
  Expect(expired.size() == 1 && expired[0] == "k-approval",
         "the expired approval is handed back to close its sessions");
  Expect(grants.size() == 0, "an expired grant is forgotten");
}

void RevokingAGrantRefusesItsTokenAtOnce() {
  ardia::TokenGrants grants;
  grants.Issue("c42", std::nullopt, 100.0, Token(1));
  grants.Issue("k-other", std::nullopt, 100.0, Token(2));
  Expect(grants.Revoke("c42"), "a live grant is revoked");
  Expect(!grants.GrantFor(Token(1), 100.0), "a revoked token is refused");
  Expect(grants.GrantFor(Token(2), 100.0) == std::string("k-other"),
         "another approval's token still works");
  Expect(!grants.Revoke("c42"), "revoking twice finds nothing");
  Expect(!grants.Revoke("never"), "revoking an unknown grant finds nothing");
}

void AskingAgainKeepsTheTokenAndMovesTheDeadline() {
  ardia::TokenGrants grants;
  grants.Issue("k-a", 130.0, 100.0, Token(1));
  std::optional<std::string> again = grants.Issue("k-a", 200.0, 120.0, Token(2));
  Expect(again == Token(1), "a live grant hands out the token it has");
  Expect(grants.GrantFor(Token(1), 150.0) == std::string("k-a"),
         "a renewed approval moves the deadline");
  Expect(!grants.GrantFor(Token(2), 150.0), "the unused fresh token isn't kept");
  std::optional<std::string> after = grants.Issue("k-a", 400.0, 250.0, Token(3));
  Expect(after == Token(3), "an expired grant gets a new token");
  Expect(!grants.GrantFor(Token(1), 260.0), "the old token stays dead");
}

void HostileGrantsAndDeadlinesAreRefused() {
  ardia::TokenGrants grants;
  using namespace std::string_literals;
  const std::string bad_ids[] = {""s,
                           "has space",
                           "line\nbreak",
                           "slash/",
                           "quote\"",
                           "nul\0x"s,
                           "\xe2\x80\xa8"};
  for (const std::string& id : bad_ids) {
    Expect(!grants.Issue(id, std::nullopt, 100.0, Token(1)),
           "a malformed grant id is refused");
  }
  Expect(!grants.Issue(std::string(ardia::kMaxTokenGrantIdBytes + 1, 'a'),
                       std::nullopt, 100.0, Token(1)),
         "an overlong grant id is refused");
  Expect(!grants.Issue("k", 90.0, 100.0, Token(1)),
         "a deadline already past is refused");
  Expect(!grants.Issue("k", std::numeric_limits<double>::infinity(), 100.0,
                       Token(1)),
         "an infinite deadline is refused");
  Expect(!grants.Issue("k", std::nan(""), 100.0, Token(1)),
         "a NaN deadline is refused");
  Expect(!grants.Issue("k", std::nullopt, std::nan(""), Token(1)),
         "a NaN clock is refused");
  Expect(!grants.Issue("k", std::nullopt, 100.0, ""),
         "an empty token is never issued");
  grants.Issue("k1", std::nullopt, 100.0, Token(1));
  Expect(!grants.Issue("k2", std::nullopt, 100.0, Token(1)),
         "a token already held by another grant is never reused");
  Expect(grants.size() == 1, "nothing refused was kept");
}

void GrantsAreBounded() {
  ardia::TokenGrants grants;
  for (size_t i = 0; i < ardia::kMaxTokenGrants; ++i) {
    Expect(grants.Issue("g" + std::to_string(i), std::nullopt, 100.0,
                        Token(static_cast<int>(i)))
               .has_value(),
           "grants up to the cap are issued");
  }
  Expect(!grants.Issue("over", std::nullopt, 100.0, Token(9999)),
         "a grant past the cap is refused");
  grants.Revoke("g0");
  Expect(grants.Issue("over", std::nullopt, 100.0, Token(9999)).has_value(),
         "a revoked slot is reused");
}

void TheNextDeadlineIsTheEarliest() {
  ardia::TokenGrants grants;
  Expect(!grants.NextDeadline(), "no grants, no deadline");
  grants.Issue("a", std::nullopt, 100.0, Token(1));
  Expect(!grants.NextDeadline(), "an untimed grant has no deadline");
  grants.Issue("b", 300.0, 100.0, Token(2));
  grants.Issue("c", 200.0, 100.0, Token(3));
  Expect(grants.NextDeadline() == 200.0, "the earliest deadline wins");
  grants.Clear();
  Expect(grants.size() == 0 && !grants.GrantFor(Token(1), 100.0),
         "clearing forgets every token");
}

}

int main() {
  AGrantedTokenIsAcceptedOnlyWhileItsApprovalLasts();
  RevokingAGrantRefusesItsTokenAtOnce();
  AskingAgainKeepsTheTokenAndMovesTheDeadline();
  HostileGrantsAndDeadlinesAreRefused();
  GrantsAreBounded();
  TheNextDeadlineIsTheEarliest();
  if (g_failures) {
    std::printf("%d failures\n", g_failures);
    return 1;
  }
  std::printf("token grant scenarios passed\n");
  return 0;
}
