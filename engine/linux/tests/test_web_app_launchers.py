import importlib.util
import io
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ENGINE = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ENGINE / 'scripts'))
import series_base  # noqa: E402

spec = importlib.util.spec_from_file_location('series_zero_fuzz', ENGINE / 'scripts/series-zero-fuzz.py')
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)

SHELL = 'chrome/browser/shell_integration_linux.cc'
SHORTCUTS = 'chrome/browser/web_applications/os_integration/web_app_shortcut_linux.cc'
STARTUP = 'chrome/browser/chrome_browser_main.cc'
WIDGET = 'chrome/browser/ui/views/frame/browser_native_widget_aura_linux.cc'
SHELL_FUNCTIONS = (
    'GetDesktopBaseName', 'QuoteArgForDesktopFileExec', 'SanitizeWebAppLauncherName', 'SharedWebAppLauncherName',
    'WebAppLauncherFolders', 'IsDefaultDataFolder', 'LauncherRunnerFor', 'GetXdgAppIdForWebApp',
    'GetWebAppLauncherName', 'ClaimWebAppLaunchers', 'DropTakenWebAppLauncher',
    'GetExistingProfileShortcutFilenames', 'GetMimeTypesRegistrationFilename', 'GetEarlierWebAppLaunchers',
    'IsAnothersWebAppLauncher', 'FindLostWebAppLaunchers', 'RemoveReplacedWebAppLaunchers', 'GetWMClassFromAppName',
)
SHORTCUT_FUNCTIONS = ('GetShortcutFileName', 'GetAppDesktopShortcutFilename', 'GetAppIconShortcutFilename')
BASE_HEADERS = (
    'base/containers/flat_set.h', 'base/files/file_enumerator.h', 'base/files/file_path.h',
    'base/files/file_util.h', 'base/hash/hash.h', 'base/no_destructor.h', 'base/strings/stringprintf.h',
    'base/synchronization/lock.h',
)

FAKE_CHROMIUM = r'''
#pragma once
#include <fnmatch.h>
#include <cassert>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <initializer_list>
#include <memory>
#include <optional>
#include <set>
#include <sstream>
#include <string>
#include <string_view>
#include <vector>

#define CHECK(condition, ...) assert(condition)
#define FROM_HERE 0

namespace base {
class FilePath {
 public:
  FilePath() = default;
  FilePath(std::string path) : path_(std::move(path)) {}
  FilePath(const char* path) : path_(path) {}
  const std::string& value() const { return path_; }
  std::string AsUTF8Unsafe() const { return path_; }
  bool empty() const { return path_.empty(); }
  bool IsParent(const FilePath& child) const { return child.path_.starts_with(path_ + "/"); }
  FilePath BaseName() const { return std::filesystem::path(path_).filename().string(); }
  FilePath DirName() const { return std::filesystem::path(path_).parent_path().string(); }
  FilePath Append(std::string_view leaf) const { return (std::filesystem::path(path_) / leaf).string(); }
  FilePath RemoveExtension() const { return path_.substr(0, path_.rfind('.')); }
  bool operator==(const FilePath&) const = default;

 private:
  std::string path_;
};
inline bool PathExists(const FilePath& path) { return std::filesystem::exists(path.value()); }
inline FilePath MakeAbsoluteFilePath(const FilePath& path) {
  std::error_code error;
  const auto resolved = std::filesystem::canonical(path.value(), error);
  return error ? FilePath() : FilePath(resolved.string());
}
inline bool ReadFileToStringWithMaxSize(const FilePath& path, std::string* out, size_t limit) {
  std::ifstream in(path.value());
  std::ostringstream text;
  text << in.rdbuf();
  *out = text.str();
  return in.good() && out->size() <= limit;
}
inline bool ReadFileToString(const FilePath& path, std::string* out) {
  return ReadFileToStringWithMaxSize(path, out, 1 << 20);
}
inline bool DeleteFile(const FilePath& path) { return std::filesystem::remove(path.value()); }
inline void TrimString(const std::string& input, std::string_view chars, std::string* out) {
  const size_t first = input.find_first_not_of(chars);
  *out = first == std::string::npos ? "" : input.substr(first, input.find_last_not_of(chars) - first + 1);
}
class FileEnumerator {
 public:
  enum FileType { FILES };
  FileEnumerator(const FilePath& root, bool, int, const std::string& pattern) {
    std::error_code error;
    for (const auto& entry : std::filesystem::directory_iterator(root.value(), error)) {
      if (fnmatch(pattern.c_str(), entry.path().filename().c_str(), 0) == 0) {
        found_.push_back(entry.path().string());
      }
    }
  }
  FilePath Next() { return next_ < found_.size() ? FilePath(found_[next_++]) : FilePath(); }

 private:
  std::vector<std::string> found_;
  size_t next_ = 0;
};
inline uint32_t PersistentHash(std::string_view text) {
  uint32_t hash = 2166136261u;
  for (const char c : text) hash = (hash ^ static_cast<unsigned char>(c)) * 16777619u;
  return hash;
}
inline std::string StringPrintf(const char* format, ...) {
  char text[4096];
  va_list args;
  va_start(args, format);
  vsnprintf(text, sizeof(text), format, args);
  va_end(args);
  return text;
}
class Lock {};
struct AutoLock {
  explicit AutoLock(Lock&) {}
  ~AutoLock() {}
};
template <class T>
class NoDestructor {
 public:
  T& operator*() { return *value_; }

 private:
  T* value_ = new T();
};
template <class T>
using flat_set = std::set<T>;
inline std::optional<std::string_view> RemovePrefix(std::string_view text, std::string_view prefix) {
  if (!text.starts_with(prefix)) return std::nullopt;
  return text.substr(prefix.size());
}
inline std::optional<std::string_view> RemoveSuffix(std::string_view text, std::string_view suffix) {
  if (!text.ends_with(suffix)) return std::nullopt;
  return text.substr(0, text.size() - suffix.size());
}
inline bool StartsWith(std::string_view text, std::string_view prefix) { return text.starts_with(prefix); }
inline std::string StrCat(std::initializer_list<std::string_view> parts) {
  std::string joined;
  for (const auto part : parts) joined += part;
  return joined;
}
inline void ReplaceChars(const std::string& input, std::string_view chars, std::string_view with, std::string* out) {
  std::string replaced;
  for (const char c : input) {
    if (chars.find(c) == std::string_view::npos) replaced += c;
    else replaced += with;
  }
  *out = replaced;
}
namespace i18n {
inline void ReplaceIllegalCharactersInPath(std::string* name, char with) {
  for (char& c : *name) {
    if (std::string_view("\"*/:<>?\\|").find(c) != std::string_view::npos) c = with;
  }
}
}
class Environment {
 public:
  static std::unique_ptr<Environment> Create() { return std::make_unique<Environment>(); }
  std::optional<std::string> GetVar(const char* name) {
    const char* value = std::getenv(name);
    return value ? std::optional<std::string>(value) : std::nullopt;
  }
};
inline constexpr int DIR_EXE = 1;
struct PathService {
  static FilePath CheckedGet(int) { return std::string(std::getenv("HOME")) + "/.mount_Ardia/lib/ardia"; }
};
enum class BlockingType { MAY_BLOCK };
struct ScopedBlockingCall {
  ScopedBlockingCall(int, BlockingType) {}
};
enum class NotFatalUntil { M162 };
}

struct RE2 {
  static void GlobalReplace(std::string* text, const char* from, const char* to) {
    const std::string_view what(from), with(to);
    for (size_t at = text->find(what); at != std::string::npos; at = text->find(what, at + with.size())) {
      text->replace(at, what.size(), with);
    }
  }
};

inline std::string Home() { return std::getenv("HOME"); }
struct AutoStart {
  static base::FilePath GetAutostartDirectory(base::Environment*) { return Home() + "/.config/autostart"; }
};
namespace chrome {
inline constexpr char kBrowserProcessExecutableName[] = "chrome";
inline bool GetDefaultUserDataDirectory(base::FilePath* out) {
  *out = base::FilePath(Home() + "/.config/ardia");
  return true;
}
}
namespace switches {
inline constexpr char kUserDataDir[] = "user-data-dir";
}
namespace webapps {
using AppId = std::string;
}
namespace web_app {
inline constexpr char kCrxAppPrefix[] = "_crx_";
base::FilePath GetAppDesktopShortcutFilename(const base::FilePath& profile_path, const std::string& app_id);
}
namespace shell_integration_linux {
inline constexpr char kWebAppDesktopIdPrefixEnvVar[] = "CHROME_WEB_APP_DESKTOP_ID_PREFIX";
inline base::FilePath GetHostXDGDataWriteLocation(base::Environment*) { return Home() + "/.local/share"; }
inline base::FilePath GetHostDesktopDirectory(base::Environment*) { return Home() + "/Desktop"; }
namespace internal {
inline bool GetNoDisplayFromDesktopFile(const std::string& contents) {
  return contents.find("\nNoDisplay=true\n") != std::string::npos;
}
}
}
'''

SCENARIOS = r'''
namespace {

const std::string kApp = "hckmnamljonkmmacoieihikbfbcjjehd";
int failures = 0;

void Expect(bool holds, const std::string& message) {
  if (!holds) {
    fprintf(stderr, "%s\n", message.c_str());
    ++failures;
  }
}

std::string Applications() { return Home() + "/.local/share/applications"; }

std::string DataFolder(const std::string& name) {
  const std::string folder = Home() + "/" + name;
  std::filesystem::create_directories(folder);
  return std::filesystem::canonical(folder).string();
}

base::FilePath Profile(const std::string& data_folder) { return data_folder + "/Default"; }

std::string Launcher(const std::string& data_folder, const std::string& app = kApp) {
  return web_app::GetAppDesktopShortcutFilename(Profile(data_folder), app).value();
}

std::string AsGKeyFileStoresIt(std::string value) {
  RE2::GlobalReplace(&value, "\\", "\\\\");
  return value;
}

void Write(const std::string& folder, const std::string& file, const std::string& command,
           const std::string& app = kApp) {
  std::filesystem::create_directories(folder);
  std::ofstream(folder + "/" + file) << "[Desktop Entry]\nName=BlueSquare\nExec="
                                     << AsGKeyFileStoresIt(command)
                                     << " --profile-directory=Default --app-id=" << app << "\n";
}

std::string ArdiaCommand(const std::string& data_folder) {
  return "/usr/lib/ardia/ardia " + shell_integration_linux::QuoteArgForDesktopFileExec("--user-data-dir=" + data_folder);
}

void Start([[maybe_unused]] const std::string& data_folder) {
#ifdef ARDIA_WEB_APP_LAUNCHERS
  shell_integration_linux::ClaimWebAppLaunchers(base::FilePath(data_folder));
#endif
}

std::set<std::string> Deleted(const std::string& data_folder) {
  std::set<std::string> names;
  for (const auto& file : shell_integration_linux::GetExistingProfileShortcutFilenames(Profile(data_folder), Applications())) {
    names.insert(file.value());
  }
  return names;
}

const std::string kShared = "chrome-" + kApp + "-Default.desktop";

void TwoDataFolders() {
  const std::string first = DataFolder("qa/Chromium");
  const std::string second = DataFolder("reading/Chromium");
  Start(first);
  const std::string one = Launcher(first);
  Write(Applications(), one, ArdiaCommand(first));
  const std::string two = Launcher(second);
  Write(Applications(), two, ArdiaCommand(second));
  Expect(one != two, "the second data folder replaced the first one's launcher: " + two);
  Expect(web_app::GetAppIconShortcutFilename(Profile(first), kApp) !=
             web_app::GetAppIconShortcutFilename(Profile(second), kApp),
         "both data folders write one icon");
  Expect(shell_integration_linux::GetMimeTypesRegistrationFilename(Profile(first), kApp) !=
             shell_integration_linux::GetMimeTypesRegistrationFilename(Profile(second), kApp),
         "both data folders write one file type package");
  Expect(shell_integration_linux::GetXdgAppIdForWebApp("_crx_" + kApp, Profile(first)) + ".desktop" == one,
         "the window class doesn't match its launcher");
  Expect(Deleted(first) == std::set<std::string>{one}, "deleting a profile reaches another data folder's launcher");
}

void AnotherBrowsersLauncher() {
  const std::string folder = DataFolder(".local/share/ardia-gpui/Chromium");
  Write(Applications(), kShared, "/usr/bin/google-chrome-stable");
  Start(folder);
  Expect(Launcher(folder) != kShared, "installing replaces Chrome's launcher: " + Launcher(folder));
  Expect(Deleted(folder).empty(), "deleting a profile deletes Chrome's launcher");
}

void MatchingDataFolderInAnotherBrowser() {
  const std::string folder = DataFolder("qa/Chromium");
  Write(Applications(), kShared, "/usr/bin/google-chrome-stable --user-data-dir=" + folder);
  Start(folder);
  Expect(Launcher(folder) != kShared, "Chrome was claimed solely because its data folder matched");
  Expect(Deleted(folder).empty(), "profile removal deletes Chrome's launcher with a matching data folder");
}

void LauncherOwnershipCombinations() {
  const std::string folder = DataFolder("qa/Chromium");
  const std::string dirs[] = {Applications(), Home() + "/Desktop", Home() + "/.config/autostart"};
  const std::string other = "/opt/chrome --user-data-dir=" + folder;
  for (int state = 0; state < 27; ++state) {
    const std::string app = kApp + std::to_string(state);
    const std::string shared = "chrome-" + app + "-Default.desktop";
    bool ours = false;
    bool foreign = false;
    int remaining = state;
    for (const auto& dir : dirs) {
      const int copy = remaining % 3;
      remaining /= 3;
      if (copy == 0) continue;
      ours |= copy == 1;
      foreign |= copy == 2;
      Write(dir, shared, copy == 1 ? ArdiaCommand(folder) : other, app);
    }
    Start(folder);
    const auto kept = [&] {
      return web_app::GetAppDesktopShortcutFilename(Profile(folder), app).value() == shared;
    };
    Expect(kept() == (ours && !foreign), "wrong startup ownership for state " + std::to_string(state));
    Expect(Deleted(folder).contains(shared) == (state % 3 == 1),
           "wrong profile cleanup for state " + std::to_string(state));
    Write(dirs[2], shared, other, app);
#ifdef ARDIA_WEB_APP_LAUNCHERS
    shell_integration_linux::DropTakenWebAppLauncher(Profile(folder), app);
#endif
    Expect(!kept(), "kept a launcher after another browser took a copy");
  }
}

void AnEarlierInstall() {
  const std::string folder = DataFolder("my data & $HOME 50% \"quoted\"/Chromium");
  Write(Applications(), kShared, ArdiaCommand(folder));
  Start(folder);
  Expect(Launcher(folder) == kShared, "an installed app lost its launcher: " + Launcher(folder));
  Expect(shell_integration_linux::GetXdgAppIdForWebApp("_crx_" + kApp, Profile(folder)) + ".desktop" == kShared,
         "an installed app's window left its dock pin");
  Expect(Deleted(folder) == std::set<std::string>{kShared}, "deleting a profile leaves its own launcher");
}

void AnotherDataFoldersEarlierInstall() {
  const std::string folder = DataFolder("qa/Chromium");
  const std::string other = DataFolder("qa/Chromium-2");
  Write(Applications(), kShared, ArdiaCommand(other));
  Start(folder);
  Expect(Launcher(folder) != kShared, "installing replaces another data folder's launcher: " + Launcher(folder));
  Expect(Deleted(folder).empty(), "deleting a profile deletes another data folder's launcher");
}

void ALauncherTakenWhileRunning() {
  const std::string folder = DataFolder(".local/share/ardia-gpui/Chromium");
  Write(Applications(), kShared, ArdiaCommand(folder));
  Start(folder);
  Write(Applications(), kShared, "/usr/bin/google-chrome-stable");
#ifdef ARDIA_WEB_APP_LAUNCHERS
  shell_integration_linux::DropTakenWebAppLauncher(Profile(folder), kApp);
#endif
  Expect(Launcher(folder) != kShared, "an update replaces the launcher another browser took: " + Launcher(folder));
}

void TheDefaultFolder(const std::string& program) {
  const std::string folder = DataFolder(".config/ardia");
  Write(Applications(), kShared, program);
  Start(folder);
  Expect(Launcher(folder) == kShared, "an app installed without --user-data-dir lost its launcher: " + program);
}

void QuotedDataFolder() {
  const std::string folder = DataFolder("qa/Chromium");
  Write(Applications(), kShared, "\"/opt/My Apps/ardia-launch\" \"--user-data-dir=" + folder + "\"");
  Start(folder);
  Expect(Launcher(folder) == kShared, "a quoted data folder lost its launcher");
}

void AmbiguousDataFolder() {
  const std::string folder = DataFolder("qa/Chromium");
  Write(Applications(), kShared, "/usr/bin/ardia \"--title=example --user-data-dir=" + folder + " text\"");
  Start(folder);
  Expect(Launcher(folder) != kShared, "a quoted title was treated as a data folder");
  Write(Applications(), kShared, ArdiaCommand(folder) + " --user-data-dir=/other");
  Start(folder);
  Expect(Launcher(folder) != kShared, "conflicting data folders were accepted");
}

void ALaterExecLine() {
  const std::string folder = DataFolder("qa/Chromium");
  const std::string later[] = {
      "\nExec=/usr/bin/google-chrome-stable",
      "\nExec = /usr/bin/google-chrome-stable",
      "\n  Exec=/usr/bin/google-chrome-stable",
      "\n[Desktop Entry]\t\nExec=/usr/bin/google-chrome-stable",
  };
  for (size_t i = 0; i < std::size(later); ++i) {
    const std::string app = kApp + std::to_string(i);
    Write(Applications(), "chrome-" + app + "-Default.desktop", ArdiaCommand(folder) + later[i], app);
  }
  Start(folder);
  for (size_t i = 0; i < std::size(later); ++i) {
    const std::string app = kApp + std::to_string(i);
    Expect(Launcher(folder, app) != "chrome-" + app + "-Default.desktop",
           "claimed a launcher whose later Exec line runs another program: " + later[i]);
  }
}

void ALauncherWithMenuActions() {
  const std::string folder = DataFolder("qa/Chromium");
  Write(Applications(), kShared, ArdiaCommand(folder) + "\n[Desktop Action compose]\nExec=" + ArdiaCommand(folder));
  Start(folder);
  Expect(Launcher(folder) == kShared, "an app with menu actions lost its launcher");
}

void AnotherProgramWithoutADataFolder() {
  const std::string folder = DataFolder(".config/ardia");
  Write(Applications(), kShared, "/opt/google/chrome/google-chrome");
  Start(folder);
  Expect(Launcher(folder) != kShared, "installing replaces Chrome's launcher: " + Launcher(folder));
}

void ADataFolderChosenAnotherWay() {
  const std::string folder = DataFolder(".config/ardia");
  const std::string commands[] = {
      "/usr/bin/ardia -user-data-dir=/other",
      ArdiaCommand(folder) + " -user-data-dir=/other",
      "/usr/bin/ardia \" --user-data-dir=/other\"",
      "/usr/bin/ardia --data-dir=/other",
      "/usr/bin/ardia -data-dir=/other",
  };
  for (size_t i = 0; i < std::size(commands); ++i) {
    const std::string app = kApp + std::to_string(i);
    Write(Applications(), "chrome-" + app + "-Default.desktop", commands[i], app);
  }
  Start(folder);
  for (size_t i = 0; i < std::size(commands); ++i) {
    const std::string app = kApp + std::to_string(i);
    Expect(Launcher(folder, app) != "chrome-" + app + "-Default.desktop",
           "claimed a launcher that runs another data folder: " + commands[i]);
  }
}

void AnAppImageLauncher() {
  const std::string folder = DataFolder("qa/Chromium");
  const std::string image = Home() + "/My Apps/Ardia.AppImage";
  setenv("APPIMAGE", image.c_str(), 1);
  setenv("APPDIR", (Home() + "/.mount_Ardia").c_str(), 1);
  const std::string data = " " + shell_integration_linux::QuoteArgForDesktopFileExec("--user-data-dir=" + folder);
  const std::string other = kApp + "other";
  Write(Applications(), kShared, shell_integration_linux::QuoteArgForDesktopFileExec(image) + data);
  Write(Applications(), "chrome-" + other + "-Default.desktop", "/opt/Other.AppImage" + data, other);
  Start(folder);
  Expect(Launcher(folder) == kShared, "an app opened through this AppImage lost its launcher: " + Launcher(folder));
  Expect(Launcher(folder, other) != "chrome-" + other + "-Default.desktop", "claimed another AppImage's launcher");
}

void AnotherAppImagesEnvironment() {
  const std::string folder = DataFolder(".config/ardia");
  setenv("APPIMAGE", "/opt/Other.AppImage", 1);
  setenv("APPDIR", "/tmp/.mount_Other", 1);
  Write(Applications(), kShared, "/opt/Other.AppImage");
  Start(folder);
  Expect(Launcher(folder) != kShared, "an inherited APPIMAGE claimed another program's launcher");
}

void AUrlWindow() {
  const std::string folder = DataFolder("qa/Chromium");
  Start(folder);
  const std::string window = shell_integration_linux::GetXdgAppIdForWebApp("example.com_/", Profile(folder));
  Expect(window == "chrome-example.com__-Default", "a --app=<url> window changed its class: " + window);
}

#ifdef ARDIA_WEB_APP_LAUNCHERS
std::vector<shell_integration_linux::WebAppLaunchers> Lost(const std::string& data_folder, bool at_login = false) {
  return shell_integration_linux::FindLostWebAppLaunchers(Profile(data_folder), {{kApp, at_login}});
}
#endif

void ALauncherAnotherDataFolderOverwrote() {
#ifdef ARDIA_WEB_APP_LAUNCHERS
  const std::string first = DataFolder("qa/Chromium");
  const std::string second = DataFolder("reading/Chromium");
  Write(Applications(), kShared, ArdiaCommand(second));
  Start(first);
  const auto lost = Lost(first);
  Expect(lost.size() == 1 && !lost[0].on_desktop, "the overwritten app isn't restored");
  Write(Applications(), Launcher(first), ArdiaCommand(first));
  Expect(shell_integration_linux::RemoveReplacedWebAppLaunchers(Profile(first), lost).empty(),
         "a restored app is still reported lost");
  Expect(base::PathExists(Applications() + "/" + kShared), "restoring deleted another data folder's launcher");
#else
  Expect(false, "nothing restores an app whose launcher another data folder overwrote");
#endif
}

void EarlierCopiesAreReplaced() {
#ifdef ARDIA_WEB_APP_LAUNCHERS
  const std::string folder = DataFolder("qa/Chromium");
  const std::string desktop = Home() + "/Desktop";
  const std::string autostart = Home() + "/.config/autostart";
  Write(Applications(), kShared, ArdiaCommand(folder));
  Write(desktop, kShared, ArdiaCommand(folder));
  Write(autostart, kShared, "/usr/bin/google-chrome-stable");
  Start(folder);
  const std::string own = Launcher(folder);
  auto lost = Lost(folder, true);
  Expect(lost.size() == 1 && lost[0].on_desktop && lost[0].at_login, "a desktop or login copy would not come back");
  lost = shell_integration_linux::RemoveReplacedWebAppLaunchers(Profile(folder), lost);
  Expect(lost.size() == 1 && base::PathExists(Applications() + "/" + kShared) &&
             base::PathExists(desktop + "/" + kShared),
         "a launcher was removed before its replacement was written");
  Write(Applications(), own, ArdiaCommand(folder));
  std::ofstream(Applications() + "/" + own, std::ios::app) << "NoDisplay=true\n";
  Expect(Lost(folder).size() == 1, "a hidden menu entry counts as a launcher");
  Write(Applications(), own, ArdiaCommand(folder));
  Expect(Lost(folder).empty(), "a visible menu entry is written again");
  Expect(Lost(folder, true).size() == 1, "an app that opens at login would not be registered again");
  Write(desktop, own, ArdiaCommand(folder));
  Write(autostart, own, ArdiaCommand(folder));
  Expect(shell_integration_linux::RemoveReplacedWebAppLaunchers(Profile(folder), lost).empty(),
         "a restored app is still reported lost");
  Expect(!base::PathExists(Applications() + "/" + kShared) && !base::PathExists(desktop + "/" + kShared),
         "the replaced launchers are left beside the new ones");
  Expect(base::PathExists(autostart + "/" + kShared), "another browser's login entry was deleted");
  Expect(shell_integration_linux::IsAnothersWebAppLauncher(Profile(folder), kShared),
         "the icon another browser's login entry names would be deleted");
  Expect(!shell_integration_linux::IsAnothersWebAppLauncher(Profile(folder), own), "an own icon would be left behind");
#else
  Expect(false, "nothing replaces the launchers an earlier install left");
#endif
}

void WindowClasses() {
  const std::string folder = DataFolder("qa/Chromium");
  Profile_ profile{base::FilePath(folder + "/Default"), {kApp}};
  Start(folder);
  const auto extension = WindowClassOf("_crx_" + kApp, &profile);
  const std::string shared = "chrome-" + kApp + "-Default";
  Expect(extension.wayland_app_id == shared && extension.wm_class_name == shared,
         "an extension's popup window changed its class: " + extension.wayland_app_id);
  profile.extensions.clear();
  const auto app = WindowClassOf("_crx_" + kApp, &profile);
  Expect(app.wayland_app_id + ".desktop" == Launcher(folder) && app.wm_class_name == app.wayland_app_id,
         "an installed app's window doesn't match its launcher: " + app.wayland_app_id);
}

}

int main(int, char** argv) {
  const std::string scenario = argv[1];
  if (scenario == "two-data-folders") TwoDataFolders();
  else if (scenario == "another-browser") AnotherBrowsersLauncher();
  else if (scenario == "matching-folder") MatchingDataFolderInAnotherBrowser();
  else if (scenario == "ownership-combinations") LauncherOwnershipCombinations();
  else if (scenario == "earlier-install") AnEarlierInstall();
  else if (scenario == "another-data-folder") AnotherDataFoldersEarlierInstall();
  else if (scenario == "taken-while-running") ALauncherTakenWhileRunning();
  else if (scenario == "default-folder") TheDefaultFolder(argv[2]);
  else if (scenario == "quoted-folder") QuotedDataFolder();
  else if (scenario == "ambiguous-folder") AmbiguousDataFolder();
  else if (scenario == "another-program") AnotherProgramWithoutADataFolder();
  else if (scenario == "data-folder-switches") ADataFolderChosenAnotherWay();
  else if (scenario == "app-image") AnAppImageLauncher();
  else if (scenario == "another-app-image") AnotherAppImagesEnvironment();
  else if (scenario == "url-window") AUrlWindow();
  else if (scenario == "later-exec") ALaterExecLine();
  else if (scenario == "menu-actions") ALauncherWithMenuActions();
  else if (scenario == "overwritten") ALauncherAnotherDataFolderOverwrote();
  else if (scenario == "replaced") EarlierCopiesAreReplaced();
  else if (scenario == "window-classes") WindowClasses();
  else return 2;
  return failures ? 1 : 0;
}
'''


def chromium_file(path, manifest, tarball):
    if path in manifest['files']:
        with series_base.open_archive(tarball) as tar:
            for member in series_base.members(tar, tarball):
                if member.name == series_base.FILES_ROOT + path:
                    return tar.extractfile(member).read(member.size)
    commit = checker.packer.helium_pin('chromium', 'commit')
    data = io.BytesIO()
    checker.download(f'https://raw.githubusercontent.com/chromium/chromium/{commit}/{path}', path, data,
                     series_base.MAX_MEMBER_BYTES)
    return data.getvalue()


WIDGET_HARNESS = r'''
namespace {
struct Profile_ {
  base::FilePath path;
  std::set<std::string> extensions;
  base::FilePath GetPath() const { return path; }
};
struct FakeBrowser {
  std::string app_name;
  Profile_* profile;
  Profile_* GetProfile() const { return profile; }
};
struct WindowClass {
  std::string wm_class_name;
  std::string wayland_app_id;
};
}
namespace web_app {
std::string GetAppIdFromApplicationName(const std::string& name) {
  return std::string(base::RemovePrefix(name, kCrxAppPrefix).value_or(name));
}
}
namespace extensions {
struct ExtensionRegistry {
  Profile_* profile;
  static std::unique_ptr<ExtensionRegistry> Get(Profile_* profile) {
    return std::make_unique<ExtensionRegistry>(ExtensionRegistry{profile});
  }
  const Profile_* GetInstalledExtension(const std::string& id) const {
    return profile->extensions.contains(id) ? profile : nullptr;
  }
};
}
struct BrowserInitState {
  FakeBrowser params;
  static const BrowserInitState* From(const FakeBrowser* browser) {
    static BrowserInitState state;
    state.params = *browser;
    return &state;
  }
  const FakeBrowser& create_params() const { return params; }
};
namespace {
WindowClass WindowClassOf(const std::string& name, Profile_* profile) {
  const FakeBrowser browser{name, profile};
  const bool is_app = true;
  WindowClass window_class;
  window_class.wm_class_name = shell_integration_linux::GetWMClassFromAppName(name);
@BLOCK@
  }
  return window_class;
}
}
'''


def patched_sources(tree):
    ident = series_base.identity('linux')
    row = series_base.find_row(ident)
    if row is None:
        raise AssertionError(checker.stale_message(ident))
    tarball = checker.fetch(row, series_base.default_cache(), checker.DEFAULT_REPO)
    manifest = series_base.read_manifest(tarball)
    paths = (SHELL, SHORTCUTS, STARTUP, WIDGET)
    for path in paths:
        (tree / path).parent.mkdir(parents=True, exist_ok=True)
        (tree / path).write_bytes(chromium_file(path, manifest, tarball))
    for step in series_base.load_series().read_series('linux'):
        touched = [path for path, _ in step.paths() if path in paths]
        if step.kind != 'chromium' or not touched:
            continue
        applied = checker.run_git_apply([f'--include={path}' for path in touched], step.patch, str(tree))
        if applied.returncode:
            raise AssertionError(f'{step.name} does not apply: {applied.stderr}')
    return {path: (tree / path).read_text() for path in paths}


def functions(source, names):
    found, body = [], None
    previous = ''
    for line in source.splitlines():
        if body is None:
            start = f'{previous}\n{line}' if re.fullmatch(r'[\w:<>]+(?: [\w:<>]+)*[&*]?', previous) else line
            match = re.match(r'(?:[\w:<>]+[&*]?\s+)+(\w+)\(', start)
            if match and match[1] in names and not start.rstrip().endswith(';'):
                body = [start]
        else:
            body.append(line)
        if body is not None and line == '}':
            found.append('\n'.join(body))
            body = None
        previous = line
    return found


class WebAppLauncherTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        compiler = shutil.which('clang++') or shutil.which('c++')
        if compiler is None:
            raise unittest.SkipTest('C++ compiler is unavailable')
        scratch = tempfile.TemporaryDirectory(prefix='ardia-web-app-launchers-')
        cls.addClassCleanup(scratch.cleanup)
        directory = pathlib.Path(scratch.name)
        cls.sources = patched_sources(directory / 'tree')
        fakes = directory / 'fakes'
        for header in BASE_HEADERS:
            (fakes / header).parent.mkdir(parents=True, exist_ok=True)
            (fakes / header).write_text('#include "fake_chromium.h"\n')
        (fakes / 'fake_chromium.h').write_text(FAKE_CHROMIUM)
        ours = sorted({line.split('//')[0].strip() for source in cls.sources.values()
                       for line in source.splitlines() if line.startswith('#include "ardia/linux/ac_linux_web_app')})
        widget = cls.sources[WIDGET]
        start = widget.index('  if (is_app && browser.GetProfile()) {')
        block = widget[start:widget.index('  } else {', start)]
        shell = functions(cls.sources[SHELL], SHELL_FUNCTIONS)
        declarations = [body[:body.index('{')].strip() + ';' for body in shell]
        claims = any('void ClaimWebAppLaunchers(' in body for body in shell)
        harness = '\n'.join([
            '#include "fake_chromium.h"',
            *ours,
            '#define ARDIA_WEB_APP_LAUNCHERS' if claims else '',
            'namespace shell_integration_linux {',
            *declarations,
            *shell,
            '}',
            'namespace web_app {',
            *functions(cls.sources[SHORTCUTS], SHORTCUT_FUNCTIONS),
            '}',
            WIDGET_HARNESS.replace('@BLOCK@', block),
            SCENARIOS,
        ])
        (directory / 'harness.cc').write_text(harness)
        cls.binary = directory / 'harness'
        compiled = subprocess.run(
            [compiler, '-std=c++20', '-I', str(fakes), '-I', str(ENGINE / 'linux/src'),
             str(directory / 'harness.cc'), '-o', str(cls.binary)],
            capture_output=True, text=True, timeout=180)
        if compiled.returncode:
            raise AssertionError(compiled.stderr)

    def run_scenario(self, scenario, *args):
        with tempfile.TemporaryDirectory(prefix='ardia-web-app-home-') as home:
            result = subprocess.run([str(self.binary), scenario, *args], env={'HOME': str(pathlib.Path(home).resolve())},
                                    capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_each_data_folder_has_launchers_of_its_own(self):
        self.run_scenario('two-data-folders')

    def test_another_browsers_launcher_is_left_alone(self):
        self.run_scenario('another-browser')

    def test_another_browser_using_the_same_data_folder_is_left_alone(self):
        self.run_scenario('matching-folder')

    def test_all_combinations_of_missing_owned_and_foreign_launcher_copies(self):
        self.run_scenario('ownership-combinations')

    def test_an_earlier_install_keeps_its_launcher(self):
        self.run_scenario('earlier-install')

    def test_another_data_folders_earlier_install_is_left_alone(self):
        self.run_scenario('another-data-folder')

    def test_a_launcher_taken_while_running_is_left_alone(self):
        self.run_scenario('taken-while-running')

    def test_an_install_in_the_default_folder_keeps_its_launcher(self):
        for program in ('/usr/lib/ardia/ardia', '/usr/lib/ardia/chrome', '"/opt/My Apps/ardia-launch"'):
            with self.subTest(program=program):
                self.run_scenario('default-folder', program)

    def test_a_quoted_data_folder_keeps_its_launcher(self):
        self.run_scenario('quoted-folder')

    def test_only_a_distinct_unambiguous_argument_selects_the_data_folder(self):
        self.run_scenario('ambiguous-folder')

    def test_the_default_folder_leaves_other_programs_alone(self):
        self.run_scenario('another-program')

    def test_a_data_folder_chosen_another_way_is_left_alone(self):
        self.run_scenario('data-folder-switches')

    def test_an_appimage_keeps_the_launcher_that_opens_it(self):
        self.run_scenario('app-image')

    def test_another_appimages_environment_claims_nothing(self):
        self.run_scenario('another-app-image')

    def test_a_later_exec_line_decides_who_owns_a_launcher(self):
        self.run_scenario('later-exec')

    def test_menu_actions_leave_a_launcher_its_own(self):
        self.run_scenario('menu-actions')

    def test_a_url_window_keeps_chromiums_class(self):
        self.run_scenario('url-window')

    def test_an_app_that_lost_its_launcher_gets_one_back(self):
        self.run_scenario('overwritten')

    def test_launchers_of_an_earlier_install_are_replaced(self):
        self.run_scenario('replaced')

    def test_only_an_extensions_window_keeps_chromiums_app_class(self):
        self.run_scenario('window-classes')

    def test_chromium_reads_at_startup_and_checks_again_before_writing_or_deleting(self):
        self.assertTrue('ClaimWebAppLaunchers(' in self.sources[STARTUP],
                        'Chromium never reads which launchers this data folder owns')
        for name in ('CreateDesktopShortcut', 'DeleteDesktopShortcuts'):
            [body] = functions(self.sources[SHORTCUTS], (name,))
            check = body.find('DropTakenWebAppLauncher(')
            self.assertTrue(0 <= check < body.find('GetAppDesktopShortcutFilename('),
                            f'{name} touches a launcher without checking who owns it now')


if __name__ == '__main__':
    unittest.main()
