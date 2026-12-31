#pragma once
#include <memory>
#include <string>
#include "chrome/browser/ui/tabs/tab_enums.h"
#include "content/public/browser/web_contents.h"
struct LastMuteMetadata {
  static const void* Key() { static const int key = 0; return &key; }
  TabMutedReason reason = TabMutedReason::kNone;
};
inline TabMutedReason GetTabAudioMutedReason(content::WebContents* contents) {
  auto* metadata = static_cast<LastMuteMetadata*>(contents->GetUserData(LastMuteMetadata::Key()));
  return metadata ? metadata->reason : TabMutedReason::kNone;
}
inline bool SetTabAudioMuted(content::WebContents* contents, bool mute, TabMutedReason reason, const std::string&) {
  auto metadata = std::make_shared<LastMuteMetadata>();
  metadata->reason = reason;
  contents->SetUserData(LastMuteMetadata::Key(), metadata);
  contents->SetAudioMuted(mute);
  return true;
}
