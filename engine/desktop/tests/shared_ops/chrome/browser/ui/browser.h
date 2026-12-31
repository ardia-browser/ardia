#pragma once
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "components/sessions/core/session_id.h"
class Profile;
class Browser {
 public:
  explicit Browser(Profile* p = nullptr, int session_id = 77) : profile_(p), session_id_(session_id) {}
  Profile* GetProfile() const { return profile_; }
  SessionID GetSessionID() const { return session_id_; }
  TabStripModel* GetTabStripModel() { return &model_; }
  Profile* profile_ = nullptr;
  SessionID session_id_;
  TabStripModel model_;
};
