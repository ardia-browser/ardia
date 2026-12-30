#ifndef ARDIA_LINUX_AC_LINUX_WEB_APP_LAUNCHERS_H_
#define ARDIA_LINUX_AC_LINUX_WEB_APP_LAUNCHERS_H_

#include <string>
#include <string_view>
#include <vector>

#include "base/containers/flat_set.h"
#include "base/files/file_enumerator.h"
#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/hash/hash.h"
#include "base/no_destructor.h"
#include "base/strings/stringprintf.h"
#include "base/synchronization/lock.h"

namespace shell_integration_linux {

std::string GetWebAppLauncherName(const base::FilePath& profile_path,
                                  const std::string& app_id);
void ClaimWebAppLaunchers(const base::FilePath& user_data_dir);
void DropTakenWebAppLauncher(const base::FilePath& profile_path,
                             const std::string& app_id);

}

namespace ardiacore {

inline std::string WebAppLauncherPrefix(const base::FilePath& user_data_dir) {
  return base::StringPrintf("ardia-%08x",
                            base::PersistentHash(user_data_dir.value()));
}

inline bool LauncherRunsInDataFolder(std::string_view contents,
                                     std::string_view exec_argument,
                                     bool default_folder) {
  std::string argument = " ";
  for (const char c : exec_argument) {
    argument.append(c == '\\' ? 2 : 1, c);
  }
  argument.push_back(' ');

  bool in_entry = false;
  while (!contents.empty()) {
    const size_t end = contents.find('\n');
    const std::string_view line = contents.substr(0, end);
    contents.remove_prefix(end == std::string_view::npos ? contents.size()
                                                         : end + 1);
    if (line.starts_with("[")) {
      in_entry = line == "[Desktop Entry]";
      continue;
    }
    if (!in_entry || !line.starts_with("Exec=")) {
      continue;
    }
    std::string_view command = line.substr(5);
    const std::string padded = " " + std::string(command) + " ";
    if (padded.find(argument) != std::string::npos) {
      return true;
    }
    if (!default_folder ||
        command.find("--user-data-dir") != std::string_view::npos) {
      return false;
    }
    const char stop = command.starts_with("\"") ? '"' : ' ';
    if (stop == '"') {
      command.remove_prefix(1);
    }
    const std::string_view program = command.substr(0, command.find(stop));
    return program == "ardia" || program.ends_with("/ardia") ||
           program.ends_with("/ardia-launch") ||
           program.ends_with("/lib/ardia/chrome");
  }
  return false;
}

enum class WebAppLauncherOwner { kNobody, kThisDataFolder, kSomeoneElse };

inline WebAppLauncherOwner OwnerOfWebAppLauncher(
    const std::string& name,
    const std::vector<base::FilePath>& launcher_folders,
    std::string_view exec_argument,
    bool default_folder) {
  WebAppLauncherOwner owner = WebAppLauncherOwner::kNobody;
  for (const base::FilePath& folder : launcher_folders) {
    const base::FilePath path = folder.Append(name + ".desktop");
    if (folder.empty() || !base::PathExists(path)) {
      continue;
    }
    std::string contents;
    if (!base::ReadFileToStringWithMaxSize(path, &contents, 1 << 20) ||
        !LauncherRunsInDataFolder(contents, exec_argument, default_folder)) {
      return WebAppLauncherOwner::kSomeoneElse;
    }
    owner = WebAppLauncherOwner::kThisDataFolder;
  }
  return owner;
}

inline base::Lock& KeptWebAppLaunchersLock() {
  static base::NoDestructor<base::Lock> lock;
  return *lock;
}

inline base::flat_set<std::string>& KeptWebAppLaunchers() {
  static base::NoDestructor<base::flat_set<std::string>> names;
  return *names;
}

inline bool KeepsWebAppLauncher(const std::string& name) {
  base::AutoLock hold(KeptWebAppLaunchersLock());
  return KeptWebAppLaunchers().contains(name);
}

inline void KeepOwnWebAppLaunchers(
    const std::string& shared_prefix,
    const std::vector<base::FilePath>& launcher_folders,
    std::string_view exec_argument,
    bool default_folder) {
  for (const base::FilePath& folder : launcher_folders) {
    base::FileEnumerator files(folder, false, base::FileEnumerator::FILES,
                               shared_prefix + "-*.desktop");
    for (base::FilePath file = files.Next(); !file.empty();
         file = files.Next()) {
      const std::string name = file.BaseName().RemoveExtension().value();
      if (OwnerOfWebAppLauncher(name, launcher_folders, exec_argument,
                                default_folder) ==
          WebAppLauncherOwner::kThisDataFolder) {
        base::AutoLock hold(KeptWebAppLaunchersLock());
        KeptWebAppLaunchers().insert(name);
      }
    }
  }
}

inline void DropWebAppLauncherIfTaken(
    const std::string& name,
    const std::vector<base::FilePath>& launcher_folders,
    std::string_view exec_argument,
    bool default_folder) {
  if (OwnerOfWebAppLauncher(name, launcher_folders, exec_argument,
                            default_folder) ==
      WebAppLauncherOwner::kSomeoneElse) {
    base::AutoLock hold(KeptWebAppLaunchersLock());
    KeptWebAppLaunchers().erase(name);
  }
}

inline std::vector<base::FilePath> ExistingWebAppLaunchers(
    const base::FilePath& directory,
    const std::string& own_prefix,
    const std::string& shared_prefix,
    const std::string& profile_suffix,
    const std::vector<base::FilePath>& launcher_folders,
    std::string_view exec_argument,
    bool default_folder) {
  std::vector<base::FilePath> launchers;
  for (const std::string& prefix : {own_prefix, shared_prefix}) {
    base::FileEnumerator files(directory, false, base::FileEnumerator::FILES,
                               prefix + "-*" + profile_suffix + ".desktop");
    for (base::FilePath file = files.Next(); !file.empty();
         file = files.Next()) {
      if (prefix == own_prefix ||
          OwnerOfWebAppLauncher(file.BaseName().RemoveExtension().value(),
                                launcher_folders, exec_argument,
                                default_folder) ==
              WebAppLauncherOwner::kThisDataFolder) {
        launchers.push_back(file.BaseName());
      }
    }
  }
  return launchers;
}

}

#endif
