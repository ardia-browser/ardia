#pragma once
#include <algorithm>
#include <vector>
#include "base/files/file_path.h"
#include "base/memory/weak_ptr.h"
#include "chrome/browser/profiles/profile_observer.h"
namespace content { class BrowserContext; }
class Profile {
 public:
  explicit Profile(std::string path = "/profiles/Default", bool otr = false, Profile* orig = nullptr)
      : path_(std::move(path)), otr_(otr), original_(orig ? orig : this) {}
  ~Profile() { NotifyWillBeDestroyed(); }
  void NotifyWillBeDestroyed() {
    shutting_down_ = true;
    auto list = observers_;
    for (auto* obs : list) obs->OnProfileWillBeDestroyed(this);
  }
  void AddObserver(ProfileObserver* obs) { observers_.push_back(obs); }
  void RemoveObserver(ProfileObserver* obs) {
    observers_.erase(std::remove(observers_.begin(), observers_.end(), obs), observers_.end());
  }
  static Profile* FromBrowserContext(Profile* p) { return p; }
  const base::FilePath& GetPath() const { return path_; }
  Profile* GetOriginalProfile() { return original_; }
  bool IsOffTheRecord() const { return otr_; }
  bool ShutdownStarted() const { return shutting_down_; }
  Profile* GetPrimaryOTRProfile(bool) { return otr_child_; }
  base::WeakPtr<Profile> GetWeakPtr() { return weak_factory_.GetWeakPtr(); }
  base::FilePath path_;
  bool otr_ = false;
  bool shutting_down_ = false;
  Profile* original_ = nullptr;
  Profile* otr_child_ = nullptr;
  std::vector<ProfileObserver*> observers_;
  base::WeakPtrFactory<Profile> weak_factory_{this};
};
