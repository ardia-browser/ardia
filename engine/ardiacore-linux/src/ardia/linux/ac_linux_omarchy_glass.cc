#include "ardia/linux/ac_linux_omarchy_glass.h"

#include <sys/stat.h>
#include <unistd.h>

#include <optional>
#include <string>
#include <utility>

#include "base/environment.h"
#include "base/files/file_path.h"
#include "base/files/file_path_watcher.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/task/single_thread_task_runner.h"
#include "base/timer/timer.h"

namespace ardia {
namespace {

constexpr base::TimeDelta kGlassWatchRetry = base::Seconds(1);
constexpr base::TimeDelta kGlassWatchSettle = base::Milliseconds(50);

bool PathExists(const base::FilePath& path) {
  struct stat metadata;
  return lstat(path.value().c_str(), &metadata) == 0;
}

bool RegularFile(const base::FilePath& path) {
  struct stat metadata;
  return lstat(path.value().c_str(), &metadata) == 0 && S_ISREG(metadata.st_mode);
}

base::FilePath ToggleDirectory() {
  const auto environment = base::Environment::Create();
  std::string state;
  if (environment->GetVar("XDG_STATE_HOME", &state) && !state.empty()) {
    return base::FilePath(state).Append("omarchy").Append("toggles").Append("hypr");
  }
  std::string home;
  if (environment->GetVar("HOME", &home) && !home.empty()) {
    return base::FilePath(home).Append(".local").Append("state").Append("omarchy").Append("toggles").Append("hypr");
  }
  return base::FilePath();
}

bool OmarchyInstalled() {
  return base::DirectoryExists(base::FilePath("/usr/share/omarchy"));
}

class OmarchyGlassMonitor {
 public:
  static OmarchyGlassMonitor& Get() {
    static base::NoDestructor<OmarchyGlassMonitor> monitor;
    return *monitor;
  }

  OmarchyGlassMonitor(const OmarchyGlassMonitor&) = delete;
  OmarchyGlassMonitor& operator=(const OmarchyGlassMonitor&) = delete;

  const LinuxOmarchyGlassStatus& status() const { return status_; }

  base::CallbackListSubscription Subscribe(
      base::RepeatingCallback<void(const LinuxOmarchyGlassStatus&)> listener) {
    Arm();
    return listeners_.Add(std::move(listener));
  }

 private:
  friend class base::NoDestructor<OmarchyGlassMonitor>;

  OmarchyGlassMonitor() { Refresh(); }
  ~OmarchyGlassMonitor() = default;

  void Arm() {
    if (watcher_) return;
    const base::FilePath directory = ToggleDirectory();
    if (directory.empty()) {
      Retry();
      return;
    }
    watcher_ = std::make_unique<base::FilePathWatcher>();
    if (!watcher_->Watch(directory, base::FilePathWatcher::Type::kNonRecursive,
                         base::BindRepeating(&OmarchyGlassMonitor::Changed, weak_factory_.GetWeakPtr()))) {
      watcher_.reset();
      Retry();
      return;
    }
    Refresh();
  }

  void Retry() {
    timer_.Start(FROM_HERE, kGlassWatchRetry,
                 base::BindOnce(&OmarchyGlassMonitor::Arm, weak_factory_.GetWeakPtr()));
  }

  void Changed(const base::FilePath&, bool error) {
    if (error) {
      watcher_.reset();
      Refresh();
      Retry();
      return;
    }
    timer_.Start(FROM_HERE, kGlassWatchSettle,
                 base::BindOnce(&OmarchyGlassMonitor::Refresh, weak_factory_.GetWeakPtr()));
  }

  void Refresh() {
    const base::FilePath directory = ToggleDirectory();
    const base::FilePath glassy = directory.Append("window-glassy.lua");
    const base::FilePath opaque = directory.Append("window-opaque.lua");
    LinuxOmarchyGlassStatus next;
    next.supported = OmarchyInstalled();
    next.active = next.supported && RegularFile(glassy) && !PathExists(opaque);
    if (next.supported == status_.supported && next.active == status_.active) return;
    status_ = next;
    listeners_.Notify(status_);
  }

  LinuxOmarchyGlassStatus status_;
  std::unique_ptr<base::FilePathWatcher> watcher_;
  base::OneShotTimer timer_;
  base::RepeatingCallbackList<void(const LinuxOmarchyGlassStatus&)> listeners_;
  base::WeakPtrFactory<OmarchyGlassMonitor> weak_factory_{this};
};

}

LinuxOmarchyGlassStatus LinuxOmarchyGlass() {
  return OmarchyGlassMonitor::Get().status();
}

base::CallbackListSubscription SubscribeLinuxOmarchyGlass(
    base::RepeatingCallback<void(const LinuxOmarchyGlassStatus&)> listener) {
  return OmarchyGlassMonitor::Get().Subscribe(std::move(listener));
}

}
