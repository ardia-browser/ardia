// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_AC_CLI_TOKEN_PROFILES_H_
#define CHROME_BROWSER_ARDIA_AC_CLI_TOKEN_PROFILES_H_

#include <cstddef>
#include <functional>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <vector>

namespace ardia {

inline constexpr size_t kMaxTokenProfiles = 256;
inline constexpr size_t kMaxTokenProfileFolderBytes = 255;

class TokenProfiles {
 public:
  TokenProfiles();
  ~TokenProfiles();
  TokenProfiles(const TokenProfiles&) = delete;
  TokenProfiles& operator=(const TokenProfiles&) = delete;

  static bool ValidFolder(std::string_view folder);

  std::optional<bool> Set(std::optional<std::vector<std::string>> folders);
  bool Allows(std::string_view folder) const;
  bool all() const { return !folders_.has_value(); }

 private:
  std::optional<std::set<std::string, std::less<>>> folders_;
};

}

#endif
