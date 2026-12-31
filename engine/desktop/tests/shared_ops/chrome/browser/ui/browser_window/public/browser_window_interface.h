#pragma once
#include "components/tabs/public/tab_interface.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
class BrowserWindowInterface {
 public:
  tabs::TabInterface* GetActiveTabInterface() { return active_; }
  tabs::TabInterface* active_ = nullptr;
  TabStripModel model;
  TabStripModel* GetTabStripModel() { return &model; }
};
