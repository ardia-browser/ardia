#ifndef ARDIA_WIN_START_FAILURE_H_
#define ARDIA_WIN_START_FAILURE_H_

#include <cstdint>
#include <string>

namespace ardia_win::start_failure {

inline constexpr uint32_t kFileMissing = 126;
inline constexpr uint32_t kInvalidImageHash = 577;
inline constexpr uint32_t kDisabledBySaferPolicy = 786;
inline constexpr uint32_t kDisabledByPolicy = 1260;
inline constexpr uint32_t kIntegrityPolicyViolation = 4551;
inline constexpr uint32_t kReputationMalicious = 4556;
inline constexpr uint32_t kReputationUnwanted = 4557;
inline constexpr uint32_t kReputationDangerousExtension = 4558;
inline constexpr uint32_t kReputationOffline = 4559;
inline constexpr uint32_t kReputationUnfriendlyFile = 4580;
inline constexpr uint32_t kReputationUnattainable = 4581;
inline constexpr uint32_t kReputationDenied = 4582;

inline constexpr wchar_t kRecordFile[] = L"start-failure.json";

enum class Kind { kLibrary, kMismatch, kRefused, kGraphics };

inline constexpr wchar_t kInstallAgain[] =
    L"Installing Ardia again from ardia.dev usually fixes this.";
inline constexpr wchar_t kBlockedHelp[] =
    L"Installing Ardia again won't help. See "
    L"https://ardia.dev/docs/windows-blocked for what you can do.";
inline constexpr wchar_t kInstallOrBlockedHelp[] =
    L"If installing Ardia again from ardia.dev doesn't help, see "
    L"https://ardia.dev/docs/windows-blocked for what you can do.";
inline constexpr wchar_t kGraphicsReason[] =
    L"Windows couldn't start the graphics Ardia needs to draw its window.";
inline constexpr wchar_t kGraphicsHelp[] =
    L"Restart this PC. If that doesn't help, install Windows updates and "
    L"update your graphics driver.";
inline constexpr wchar_t kHasToClose[] = L"Ardia has to close.";
inline constexpr wchar_t kGraphicsStopped[] =
    L"The graphics it draws its window with stopped working.";

inline bool BlockedByPolicy(uint32_t error) {
  switch (error) {
    case kDisabledBySaferPolicy:
    case kDisabledByPolicy:
    case kIntegrityPolicyViolation:
    case kReputationMalicious:
    case kReputationUnwanted:
    case kReputationDangerousExtension:
    case kReputationOffline:
    case kReputationUnfriendlyFile:
    case kReputationUnattainable:
    case kReputationDenied:
      return true;
    default:
      return false;
  }
}

inline std::wstring LibraryReason(uint32_t error) {
  const std::wstring what =
      BlockedByPolicy(error)
          ? L"Windows blocked Ardia because of a security policy on this PC, "
            L"such as Smart App Control or one set by your organization"
      : error == kInvalidImageHash
          ? L"Windows couldn't verify Ardia's app library. The file may be "
            L"damaged, or a security policy on this PC may be blocking it"
      : error == kFileMissing
          ? L"A file Ardia needs is missing from its folder"
          : L"Ardia's app library could not be loaded";
  return what + L" (Windows error " + std::to_wstring(error) + L").";
}

inline std::wstring LibraryAdvice(uint32_t error) {
  return BlockedByPolicy(error)        ? kBlockedHelp
         : error == kInvalidImageHash ? kInstallOrBlockedHelp
                                      : kInstallAgain;
}

inline std::wstring Advice(Kind kind, int64_t code) {
  switch (kind) {
    case Kind::kLibrary:
      return LibraryAdvice(static_cast<uint32_t>(code));
    case Kind::kMismatch:
      return kInstallAgain;
    case Kind::kRefused:
      return std::wstring();
    case Kind::kGraphics:
      return kGraphicsHelp;
  }
  return std::wstring();
}

inline const char* Name(Kind kind) {
  switch (kind) {
    case Kind::kLibrary:
      return "library";
    case Kind::kMismatch:
      return "mismatch";
    case Kind::kRefused:
      return "refused";
    case Kind::kGraphics:
      return "graphics";
  }
  return "";
}

inline std::string Record(Kind kind, int64_t code) {
  const bool blocked = kind == Kind::kLibrary &&
                       BlockedByPolicy(static_cast<uint32_t>(code));
  return std::string("{\"kind\":\"") + Name(kind) +
         "\",\"code\":" + std::to_string(code) +
         ",\"blockedByPolicy\":" + (blocked ? "true" : "false") + "}\n";
}

inline std::wstring DialogText(const std::wstring& reason,
                               const std::wstring& advice,
                               const std::wstring& log,
                               const std::wstring& title =
                                   L"Ardia couldn't start.") {
  std::wstring text = title + L"\n\n" + reason;
  if (!advice.empty()) {
    text += L"\n\n" + advice;
  }
  if (!log.empty()) {
    text += (advice.empty() ? L"\n\n" : L" ");
    text += L"The details are in " + log + L".";
  }
  return text;
}

}

#endif
