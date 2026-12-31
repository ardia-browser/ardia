#pragma once
class Profile;
class ProfileObserver {
 public:
  virtual ~ProfileObserver() = default;
  virtual void OnProfileWillBeDestroyed(Profile*) {}
};
