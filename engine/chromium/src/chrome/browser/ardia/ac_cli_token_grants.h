// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_AC_CLI_TOKEN_GRANTS_H_
#define CHROME_BROWSER_ARDIA_AC_CLI_TOKEN_GRANTS_H_

#include <cstddef>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace ardia {

inline constexpr size_t kMaxTokenGrants = 64;
inline constexpr size_t kMaxTokenGrantIdBytes = 64;

class TokenGrants {
 public:
  TokenGrants();
  ~TokenGrants();
  TokenGrants(const TokenGrants&) = delete;
  TokenGrants& operator=(const TokenGrants&) = delete;

  static bool ValidGrantId(std::string_view grant);

  std::optional<std::string> Issue(std::string_view grant,
                                   std::optional<double> until,
                                   double now,
                                   std::string fresh_token);
  bool Revoke(std::string_view grant);
  std::optional<std::string> GrantFor(std::string_view token,
                                      double now) const;
  bool Live(std::string_view grant, double now) const;
  std::vector<std::string> TakeExpired(double now);
  std::optional<double> NextDeadline() const;
  void Clear();
  size_t size() const { return grants_.size(); }

 private:
  struct Grant {
    std::string token;
    std::optional<double> until;
  };

  std::map<std::string, Grant, std::less<>> grants_;
};

}

#endif
