#pragma once
#include <algorithm>
#include <map>
#include <vector>
#include "base/files/file_path.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager_observer.h"
class ProfileManager {
 public:
  ~ProfileManager() {
    auto list = observers_;
    for (auto* obs : list) obs->OnProfileManagerDestroying();
  }
  static base::FilePath GetInitialProfileDir() { return base::FilePath("Default"); }
  base::FilePath user_data_dir() const { return base::FilePath("/profiles"); }
  Profile* GetProfileByPath(const base::FilePath& path) {
    auto it = by_path_.find(path);
    return it == by_path_.end() ? nullptr : it->second;
  }
  std::vector<Profile*> GetLoadedProfiles() const {
    std::vector<Profile*> out;
    for (const auto& [p, prof] : by_path_) out.push_back(prof);
    return out;
  }
  void AddProfile(Profile* profile) {
    by_path_[profile->GetPath()] = profile;
    for (auto* obs : observers_) obs->OnProfileAdded(profile);
  }
  void AddObserver(ProfileManagerObserver* obs) { observers_.push_back(obs); }
  void RemoveObserver(ProfileManagerObserver* obs) {
    observers_.erase(std::remove(observers_.begin(), observers_.end(), obs), observers_.end());
  }
  std::map<base::FilePath, Profile*> by_path_;
  std::vector<ProfileManagerObserver*> observers_;
};
