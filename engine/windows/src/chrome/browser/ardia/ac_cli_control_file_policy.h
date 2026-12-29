// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_AC_CLI_CONTROL_FILE_POLICY_H_
#define CHROME_BROWSER_ARDIA_AC_CLI_CONTROL_FILE_POLICY_H_

#include <algorithm>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

namespace ardia::cli_control_file {

inline constexpr uint32_t kDirectoryAttribute = 0x10;
inline constexpr uint32_t kReparseAttribute = 0x400;
inline constexpr uint32_t kPersistentAcls = 0x8;
inline constexpr uint8_t kAllowAce = 0;
inline constexpr uint8_t kDenyAce = 1;
inline constexpr uint8_t kInheritOnlyAce = 0x8;
inline constexpr uint32_t kAddFile = 0x2;
inline constexpr uint32_t kAddSubfolder = 0x4;
inline constexpr uint32_t kWriteExtendedAttributes = 0x10;
inline constexpr uint32_t kDeleteChild = 0x40;
inline constexpr uint32_t kWriteAttributes = 0x100;
inline constexpr uint32_t kDelete = 0x10000;
inline constexpr uint32_t kWriteDacl = 0x40000;
inline constexpr uint32_t kWriteOwner = 0x80000;
inline constexpr uint32_t kGenericAll = 0x10000000;
inline constexpr uint32_t kGenericWrite = 0x40000000;
inline constexpr uint32_t kFolderWriteAccess =
    kAddFile | kAddSubfolder | kWriteExtendedAttributes | kDeleteChild |
    kWriteAttributes | kDelete | kWriteDacl | kWriteOwner | kGenericAll |
    kGenericWrite;
inline constexpr uint32_t kFileAllAccess = 0x1F01FF;
inline constexpr uint32_t kErrorAccessDenied = 5;
inline constexpr uint32_t kErrorSharingViolation = 32;
inline constexpr uint32_t kErrorLockViolation = 33;
inline constexpr int kRenameAttempts = 20;
inline constexpr uint32_t kRenameWaitMs = 100;
inline constexpr std::wstring_view kLocalSystem = L"S-1-5-18";
inline constexpr std::wstring_view kAdministrators = L"S-1-5-32-544";

struct Ace {
  uint8_t type = 0;
  uint8_t flags = 0;
  uint32_t mask = 0;
  std::wstring sid;
};

struct Security {
  std::wstring owner;
  bool has_dacl = false;
  bool dacl_protected = false;
  std::vector<Ace> aces;
};

struct Entry {
  uint32_t attributes = 0;
  uint32_t links = 0;
  uint32_t volume_flags = 0;
  std::wstring final_path;
  Security security;
};

struct Identity {
  std::wstring user;
  std::wstring owner;
};

struct Refusal {
  std::string_view message;
  std::string_view step;
};

inline bool ValidSid(std::wstring_view sid) {
  const std::wstring_view rest =
      sid.substr(sid.starts_with(L"S-1-") ? 4 : sid.size());
  return rest.find(L'-') != rest.npos && rest.front() != L'-' &&
         rest.back() != L'-' && rest.find(L"--") == rest.npos &&
         rest.find_first_not_of(L"0123456789-") == rest.npos;
}

inline std::wstring OwnerOnlySddl(std::wstring_view user) {
  return ValidSid(user) ? L"D:P(A;;FA;;;" + std::wstring(user) + L")"
                        : std::wstring();
}

inline std::wstring PrivateFolderSddl(std::wstring_view user) {
  if (!ValidSid(user)) {
    return std::wstring();
  }
  const std::wstring sid(user);
  return L"O:" + sid + L"D:P(A;OICI;FA;;;" + sid +
         L")(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
}

inline bool IsLocalDrivePath(std::wstring_view path) {
  if (path.size() < 7 || !path.starts_with(L"\\\\?\\")) {
    return false;
  }
  const wchar_t drive = path[4];
  return path[5] == L':' && path[6] == L'\\' &&
         ((drive >= L'A' && drive <= L'Z') || (drive >= L'a' && drive <= L'z'));
}

inline bool Owns(const Identity& who, std::wstring_view sid) {
  return ValidSid(sid) && (sid == who.user || sid == who.owner);
}

inline bool Trusts(const Identity& who, std::wstring_view sid) {
  return Owns(who, sid) || sid == kLocalSystem || sid == kAdministrators;
}

inline Refusal UnsafeFolder(const Entry& folder, const Identity& who) {
  if (!(folder.attributes & kDirectoryAttribute)) {
    return {" isn't a folder.", "openFolder"};
  }
  if (folder.attributes & kReparseAttribute) {
    return {" is a link, so the control token isn't published there.",
            "folderLink"};
  }
  if (!IsLocalDrivePath(folder.final_path)) {
    return {
        " isn't on a local drive, so the control token isn't published there.",
        "notLocal"};
  }
  if (!(folder.volume_flags & kPersistentAcls)) {
    return {
        " is on a disk that doesn't keep permissions, so anyone could read "
        "the control token there.",
        "noPermissions"};
  }
  if (!Owns(who, folder.security.owner)) {
    return {" belongs to another user.", "owner"};
  }
  if (!folder.security.has_dacl) {
    return {" has no access list, so anyone can write there.", "accessList"};
  }
  for (const Ace& ace : folder.security.aces) {
    if (ace.type == kDenyAce || (ace.flags & kInheritOnlyAce)) {
      continue;
    }
    if (ace.type != kAllowAce ||
        (!Trusts(who, ace.sid) && (ace.mask & kFolderWriteAccess))) {
      return {" has an access list that lets someone else write there.",
              "accessList"};
    }
  }
  return {};
}

inline bool LeftByAdministratorStart(const Security& security,
                                     const Identity& who) {
  return security.owner == kAdministrators && ValidSid(who.user) &&
         std::ranges::any_of(security.aces, [&who](const Ace& ace) {
           return ace.type == kAllowAce && !(ace.flags & kInheritOnlyAce) &&
                  ace.sid == who.user &&
                  (ace.mask & kFileAllAccess) == kFileAllAccess;
         });
}

template <typename Deleted>
inline bool CanMakePrivate(const Entry& folder,
                           const Identity& who,
                           Deleted deleted) {
  const std::string_view step = UnsafeFolder(folder, who).step;
  return (step == "accessList" ||
          (step == "owner" &&
           LeftByAdministratorStart(folder.security, who))) &&
         std::ranges::none_of(folder.security.aces, [&](const Ace& ace) {
           return ace.type == kAllowAce && !(ace.flags & kInheritOnlyAce) &&
                  !Trusts(who, ace.sid) &&
                  (ace.mask & (kWriteDacl | kWriteOwner | kGenericAll)) &&
                  !deleted(ace.sid);
         });
}

inline bool OwnerOnlyFile(const Entry& file, const Identity& who) {
  const Security& security = file.security;
  return !(file.attributes & (kDirectoryAttribute | kReparseAttribute)) &&
         file.links == 1 && Owns(who, security.owner) && security.has_dacl &&
         security.dacl_protected && security.aces.size() == 1 &&
         security.aces[0].type == kAllowAce && security.aces[0].flags == 0 &&
         security.aces[0].mask == kFileAllAccess && ValidSid(who.user) &&
         security.aces[0].sid == who.user;
}

inline bool Publishes(uint64_t live_generation, uint64_t generation) {
  return live_generation == generation;
}

enum class RenameResult { kDone, kFailed, kStopped };

inline RenameResult RenameWhenFree(auto publishes,
                                   auto rename,
                                   auto wait,
                                   auto dispose) {
  for (int attempt = 1;; ++attempt) {
    if (!publishes()) {
      dispose();
      return RenameResult::kStopped;
    }
    const uint32_t error = rename();
    if (error == 0) {
      return RenameResult::kDone;
    }
    if (attempt >= kRenameAttempts ||
        (error != kErrorAccessDenied && error != kErrorSharingViolation &&
         error != kErrorLockViolation)) {
      return RenameResult::kFailed;
    }
    wait(kRenameWaitMs);
  }
}

}

#endif
