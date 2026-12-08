// Copyright 2026 Ardia. Apache-2.0.

#include "chrome/browser/ardia/ac_cli_token_profiles.h"

#include <utility>

namespace ardia {

TokenProfiles::TokenProfiles() = default;
TokenProfiles::~TokenProfiles() = default;

bool TokenProfiles::ValidFolder(std::string_view folder) {
  if (folder.empty() || folder.size() > kMaxTokenProfileFolderBytes ||
      folder == "." || folder == "..") {
    return false;
  }
  for (char c : folder) {
    if (c == '/' || c == '\\' || c == '\0') {
      return false;
    }
  }
  return true;
}

std::optional<bool> TokenProfiles::Set(
    std::optional<std::vector<std::string>> folders) {
  if (!folders) {
    const bool changed = folders_.has_value();
    folders_.reset();
    return changed;
  }
  if (folders->size() > kMaxTokenProfiles) {
    return std::nullopt;
  }
  std::set<std::string, std::less<>> wanted;
  for (std::string& folder : *folders) {
    if (!ValidFolder(folder)) {
      return std::nullopt;
    }
    wanted.insert(std::move(folder));
  }
  const bool changed = !folders_ || *folders_ != wanted;
  folders_ = std::move(wanted);
  return changed;
}

bool TokenProfiles::Allows(std::string_view folder) const {
  return !folders_ || folders_->contains(folder);
}

}
