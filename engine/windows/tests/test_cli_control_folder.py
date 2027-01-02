import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest


TESTS = pathlib.Path(__file__).resolve().parent
ENGINE = TESTS.parent
CHROMIUM = ENGINE.parent / "chromium/src"
CHROMIUM_STUBS = CHROMIUM / "chrome/browser/ardia/tests/control_file"

WINDOWS = sys.platform == "win32"
COMPILER = shutil.which("clang++" if WINDOWS else "x86_64-w64-mingw32-g++")
RUNNER = [] if WINDOWS else [shutil.which("wine")]

BASE = {
    "base/files/file_path.h": r"""#pragma once
#include <ostream>
#include <string>
#include <utility>
#define FILE_PATH_LITERAL(text) L##text
namespace base {
class FilePath {
 public:
  FilePath() = default;
  explicit FilePath(std::wstring path) : path_(std::move(path)) {}
  const std::wstring& value() const { return path_; }
  bool empty() const { return path_.empty(); }
  FilePath DirName() const { return FilePath(path_.substr(0, path_.rfind(L'\\'))); }
  FilePath BaseName() const { return FilePath(path_.substr(path_.rfind(L'\\') + 1)); }
  FilePath Append(const std::wstring& name) const { return FilePath(path_ + L"\\" + name); }

 private:
  std::wstring path_;
};
inline std::ostream& operator<<(std::ostream& out, const FilePath& path) {
  return out << std::string(path.value().begin(), path.value().end());
}
}
""",
    "base/logging.h": r"""#pragma once
#include <iostream>
#include <string>
#define LOG(severity) std::cerr
#define PLOG(severity) std::cerr
namespace logging {
inline std::string SystemErrorCodeToString(unsigned long code) { return "error " + std::to_string(code); }
}
""",
    "base/no_destructor.h": r"""#pragma once
#include <utility>
namespace base {
template <typename T>
class NoDestructor {
 public:
  template <typename... Args>
  explicit NoDestructor(Args&&... args) : value_(new T(std::forward<Args>(args)...)) {}
  T& operator*() { return *value_; }
  T* operator->() { return value_; }

 private:
  T* value_;
};
}
""",
    "base/strings/strcat.h": r"""#pragma once
#include <initializer_list>
#include <string>
#include <string_view>
namespace base {
inline std::string StrCat(std::initializer_list<std::string_view> parts) {
  std::string joined;
  for (std::string_view part : parts) joined += part;
  return joined;
}
}
""",
    "base/strings/string_number_conversions.h": r"""#pragma once
#include <cstdint>
#include <string>
#include <vector>
namespace base {
inline std::string HexEncode(const std::vector<uint8_t>& bytes) {
  std::string text;
  for (uint8_t byte : bytes) {
    text += "0123456789ABCDEF"[byte >> 4];
    text += "0123456789ABCDEF"[byte & 15];
  }
  return text;
}
}
""",
    "base/strings/utf_string_conversions.h": r"""#pragma once
#include <string>
namespace base {
inline std::string WideToUTF8(const std::wstring& text) { return std::string(text.begin(), text.end()); }
inline std::wstring ASCIIToWide(const std::string& text) { return std::wstring(text.begin(), text.end()); }
}
""",
    "base/win/scoped_handle.h": r"""#pragma once
#include <windows.h>
#include <utility>
namespace base::win {
class ScopedHandle {
 public:
  ScopedHandle() = default;
  explicit ScopedHandle(HANDLE handle) : handle_(handle) {}
  ScopedHandle(ScopedHandle&& other) : handle_(std::exchange(other.handle_, nullptr)) {}
  ScopedHandle& operator=(ScopedHandle&& other) {
    std::swap(handle_, other.handle_);
    return *this;
  }
  ~ScopedHandle() {
    if (is_valid()) ::CloseHandle(handle_);
  }
  bool is_valid() const { return handle_ && handle_ != INVALID_HANDLE_VALUE; }
  HANDLE get() const { return handle_; }

 private:
  HANDLE handle_ = nullptr;
};
}
""",
}

WINE_ACCESS_LISTS = r"""#pragma once
#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#include <map>
#include <string>

inline std::map<std::wstring, std::wstring>& Lists() {
  static std::map<std::wstring, std::wstring> lists;
  return lists;
}
inline std::map<std::wstring, std::wstring>& Owners() {
  static std::map<std::wstring, std::wstring> owners;
  return owners;
}
inline std::wstring SidString(PSID sid) {
  wchar_t* text = nullptr;
  ConvertSidToStringSidW(sid, &text);
  return text ? text : L"";
}
inline std::wstring Me() {
  HANDLE token = nullptr;
  char room[sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE];
  DWORD size = 0;
  OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
  GetTokenInformation(token, TokenUser, room, sizeof(room), &size);
  CloseHandle(token);
  return SidString(reinterpret_cast<TOKEN_USER*>(room)->User.Sid);
}
inline std::wstring PathOf(HANDLE handle) {
  wchar_t path[1024];
  return std::wstring(path, GetFinalPathNameByHandleW(handle, path, 1024, 0));
}
inline std::wstring ListOf(std::wstring path) {
  if (path.find(L"\\.ArdiaControl.json.") == std::wstring::npos) {
    for (size_t end = path.size(); end != std::wstring::npos; end = path.rfind(L'\\')) {
      path.resize(end);
      if (auto found = Lists().find(path); found != Lists().end()) return found->second;
    }
  }
  return L"D:P(A;;FA;;;" + Me() + L")";
}
inline DWORD DoubledGetSecurityInfo(HANDLE handle, SE_OBJECT_TYPE, SECURITY_INFORMATION, PSID* owner, PSID*,
                                    PACL* dacl, PACL*, PSECURITY_DESCRIPTOR* descriptor) {
  const std::wstring path = PathOf(handle);
  const std::wstring holder = Owners().contains(path) ? Owners()[path] : Me();
  if (!ConvertStringSecurityDescriptorToSecurityDescriptorW((L"O:" + holder + ListOf(path)).c_str(),
                                                            SDDL_REVISION_1, descriptor, nullptr)) {
    return GetLastError();
  }
  BOOL present = FALSE, defaulted = FALSE;
  if (owner) GetSecurityDescriptorOwner(*descriptor, owner, &defaulted);
  if (dacl) GetSecurityDescriptorDacl(*descriptor, &present, dacl, &defaulted);
  return ERROR_SUCCESS;
}
inline DWORD DoubledSetSecurityInfo(HANDLE handle, SE_OBJECT_TYPE, SECURITY_INFORMATION what, PSID owner, PSID,
                                    PACL dacl, PACL) {
  SECURITY_DESCRIPTOR absolute;
  InitializeSecurityDescriptor(&absolute, SECURITY_DESCRIPTOR_REVISION);
  SetSecurityDescriptorDacl(&absolute, TRUE, dacl, FALSE);
  wchar_t* text = nullptr;
  if (!ConvertSecurityDescriptorToStringSecurityDescriptorW(&absolute, SDDL_REVISION_1,
                                                            DACL_SECURITY_INFORMATION, &text, nullptr)) {
    return GetLastError();
  }
  std::wstring list = text;
  if (what & PROTECTED_DACL_SECURITY_INFORMATION) list.insert(2, L"P");
  Lists()[PathOf(handle)] = list;
  if (what & OWNER_SECURITY_INFORMATION) Owners()[PathOf(handle)] = SidString(owner);
  return ERROR_SUCCESS;
}
#define GetSecurityInfo DoubledGetSecurityInfo
#define SetSecurityInfo DoubledSetSecurityInfo
"""

SCENARIOS = r"""#include <windows.h>
#include <aclapi.h>
#include <sddl.h>
#ifdef _MSC_VER
#include <winternl.h>
#endif
#include <iostream>
#include <string>
#include "chrome/browser/ardia/ac_cli_control_file.h"

namespace {

void Check(bool passed, const std::string& what) {
  if (!passed) {
    std::cerr << "FAILED: " << what << " (error " << GetLastError() << ")\n";
    ExitProcess(1);
  }
}

template <typename Result>
std::string Message(const Result& result, const std::string& step, bool system_error) {
  if constexpr (requires { result.message; }) {
    Check(result.step == step, "unexpected publication step for " + result.message);
    Check((result.system_error != 0) == system_error, "unexpected system error for " + result.message);
    return result.message;
  } else {
    return result;
  }
}

HANDLE Open(const std::wstring& path, DWORD access) {
  HANDLE handle = CreateFileW(path.c_str(), access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                              nullptr, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, nullptr);
  Check(handle != INVALID_HANDLE_VALUE, "open a path");
  return handle;
}

DWORD Offer(const std::wstring& path, const std::wstring& sddl) {
  PSECURITY_DESCRIPTOR descriptor = nullptr;
  Check(ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.c_str(), SDDL_REVISION_1, &descriptor, nullptr),
        "read an access list");
  PSID owner = nullptr;
  PACL dacl = nullptr;
  BOOL present = FALSE, defaulted = FALSE;
  GetSecurityDescriptorOwner(descriptor, &owner, &defaulted);
  GetSecurityDescriptorDacl(descriptor, &present, &dacl, &defaulted);
  HANDLE handle = Open(path, FILE_LIST_DIRECTORY | READ_CONTROL | WRITE_DAC | (owner ? WRITE_OWNER : 0));
  const DWORD offered = SetSecurityInfo(handle, SE_FILE_OBJECT,
                                        DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION |
                                            (owner ? OWNER_SECURITY_INFORMATION : 0),
                                        owner, nullptr, dacl, nullptr);
  CloseHandle(handle);
  return offered;
}

void Give(const std::wstring& path, const std::wstring& sddl) {
  Check(Offer(path, sddl) == ERROR_SUCCESS, "set an access list");
}

std::wstring Access(const std::wstring& path) {
  HANDLE handle = Open(path, READ_CONTROL);
  PSECURITY_DESCRIPTOR descriptor = nullptr;
  PACL dacl = nullptr;
  Check(GetSecurityInfo(handle, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, nullptr, nullptr, &dacl, nullptr,
                        &descriptor) == ERROR_SUCCESS,
        "read back an access list");
  wchar_t* text = nullptr;
  Check(ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor, SDDL_REVISION_1, DACL_SECURITY_INFORMATION,
                                                             &text, nullptr),
        "print an access list");
  CloseHandle(handle);
  return text;
}

std::wstring Account() {
  HANDLE token = nullptr;
  char room[sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE];
  DWORD size = 0;
  Check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token) &&
            GetTokenInformation(token, TokenUser, room, sizeof(room), &size),
        "read the account");
  wchar_t* text = nullptr;
  Check(ConvertSidToStringSidW(reinterpret_cast<TOKEN_USER*>(room)->User.Sid, &text), "print the account");
  CloseHandle(token);
  return text;
}

#ifdef _MSC_VER
NTSTATUS CreateUnder(HANDLE folder, std::wstring name) {
  UNICODE_STRING relative;
  relative.Buffer = name.data();
  relative.Length = static_cast<USHORT>(name.size() * sizeof(wchar_t));
  relative.MaximumLength = relative.Length;
  OBJECT_ATTRIBUTES attributes;
  InitializeObjectAttributes(&attributes, &relative, OBJ_CASE_INSENSITIVE, folder, nullptr);
  IO_STATUS_BLOCK status{};
  HANDLE made = nullptr;
  const NTSTATUS created = NtCreateFile(&made, GENERIC_WRITE | SYNCHRONIZE, &attributes, &status, nullptr,
                                        FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_CREATE,
                                        FILE_SYNCHRONOUS_IO_NONALERT | FILE_NON_DIRECTORY_FILE, nullptr, 0);
  if (created >= 0) CloseHandle(made);
  return created;
}

void OldHandlesDoNotOutliveTheAccessList(const std::wstring& folder, const std::wstring& me) {
  Check(CreateDirectoryW(folder.c_str(), nullptr), "make a folder to hold open");
  Give(folder, L"D:P(A;;FA;;;" + me + L")");
  HANDLE held = Open(folder, FILE_LIST_DIRECTORY | FILE_ADD_FILE | FILE_TRAVERSE);
  Check(CreateUnder(held, L"while allowed") >= 0, "the held folder takes a file while its list allows it");
  Give(folder, L"D:P(A;;0x1200a9;;;" + me + L")");
  Check(CreateUnder(held, L"after") == static_cast<NTSTATUS>(0xC0000022),
        "a handle opened before the list changed can't add a file afterwards");
  CloseHandle(held);
  Give(folder, L"D:P(A;OICI;FA;;;" + me + L")");
}
#endif

std::string Refusal(const std::wstring& data, const std::string& step = {}, bool system_error = false) {
  ardia::SetLiveGeneration(1);
  return Message(ardia::WriteControlFile(base::FilePath(data + L"\\ArdiaControl.json"), "{}", 1), step, system_error);
}

void Publish(const std::wstring& data) {
  const std::string refused = Refusal(data);
  Check(refused.empty(), refused);
  Check(GetFileAttributesW((data + L"\\ArdiaControl.json").c_str()) != INVALID_FILE_ATTRIBUTES,
        "the connection file is there");
}

}

int main() {
  wchar_t here[MAX_PATH];
  Check(GetCurrentDirectoryW(MAX_PATH, here), "find the scratch folder");
  const std::wstring me = Account();
  const std::wstring trusted = L"(A;OICI;FA;;;" + me + L")(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

  const std::wstring shared = std::wstring(here) + L"\\shared";
  const std::wstring data = shared + L"\\User Data";
  const std::wstring profile = data + L"\\Default";
  Check(CreateDirectoryW(shared.c_str(), nullptr), "make the parent");
  Give(shared, L"D:P" + trusted + L"(A;OICI;0x1301bf;;;WD)");
  Check(CreateDirectoryW(data.c_str(), nullptr) && CreateDirectoryW(profile.c_str(), nullptr), "make the data folder");
  Check(Access(profile).find(L";;;WD)") != std::wstring::npos, "the profile starts out writable by everyone");

  Publish(data);
  Check(Access(data).starts_with(L"D:P"), "the data folder inherits nothing");
  Check(Access(data).find(L";;;WD)") == std::wstring::npos, "nobody else can write to the data folder");
  Check(Access(profile).find(L";;;WD)") == std::wstring::npos, "nobody else can write to what was already in it");
  Publish(data);

  const std::wstring blocked = data + L"\\blocked";
  Check(CreateDirectoryW(blocked.c_str(), nullptr), "make a private folder");
  Check(CreateDirectoryW((blocked + L"\\ArdiaControl.json").c_str(), nullptr), "block the rename with a directory");
  Check(!Refusal(blocked, "rename", true).empty(), "a refused rename reports its system error");

  const std::wstring held = std::wstring(here) + L"\\everyone may change permissions";
  Check(CreateDirectoryW(held.c_str(), nullptr), "make a held data folder");
  Give(held, L"D:P" + trusted + L"(A;OICI;FA;;;WD)");
  Check(!Refusal(held, "accessList").empty(), "a folder another account could take back is refused");
  Check(Access(held).find(L";;;WD)") != std::wstring::npos, "and its access list is left alone");
#ifdef _MSC_VER
  OldHandlesDoNotOutliveTheAccessList(std::wstring(here) + L"\\held open", me);
#endif

  const std::wstring left = std::wstring(here) + L"\\left by an administrator start";
  Check(CreateDirectoryW(left.c_str(), nullptr), "make a second data folder");
  const DWORD offered = Offer(left, L"O:BAD:P" + trusted);
  if (offered == ERROR_INVALID_OWNER) {
    std::cout << "skipped the administrator start: only an elevated run can make its folder\n";
  } else {
    Check(offered == ERROR_SUCCESS, "give the folder to Administrators");
    Publish(left);
  }
  std::cout << "control folder scenarios passed\n";
  return 0;
}
"""


@unittest.skipUnless(COMPILER and all(RUNNER), "needs clang++ on Windows, or MinGW and Wine elsewhere")
class ControlFolderTests(unittest.TestCase):
    def test_a_data_folder_others_can_write_to_is_made_private_and_published(self):
        with tempfile.TemporaryDirectory(prefix="ardia-control-folder-") as temporary:
            scratch = pathlib.Path(temporary)
            for name, text in {**BASE, "scenarios.cc": SCENARIOS, "wine_access_lists.h": WINE_ACCESS_LISTS}.items():
                path = scratch / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            binary = scratch / "scenarios.exe"
            platform = (
                ["-D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH", "-lntdll"]
                if WINDOWS
                else ["-static", "-include", scratch / "wine_access_lists.h"]
            )
            built = subprocess.run(
                [
                    COMPILER, "-std=c++20", "-DNOMINMAX", *platform,
                    *[f"-I{folder}" for folder in (scratch, ENGINE / "src", CHROMIUM_STUBS, CHROMIUM)],
                    ENGINE / "src/chrome/browser/ardia/ac_cli_control_file.cc", scratch / "scenarios.cc",
                    "-o", binary, "-ladvapi32",
                ],
                capture_output=True, text=True, timeout=300,
            )
            self.assertEqual(built.returncode, 0, built.stderr)
            (scratch / "run").mkdir()
            ran = subprocess.run(
                [*RUNNER, binary], cwd=scratch / "run", env={"WINEDEBUG": "-all", **os.environ},
                capture_output=True, text=True, errors="replace", timeout=300,
            )
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
            self.assertIn("control folder scenarios passed", ran.stdout)
            if os.environ.get("CI"):
                self.assertNotIn("skipped", ran.stdout)


if __name__ == "__main__":
    unittest.main()
