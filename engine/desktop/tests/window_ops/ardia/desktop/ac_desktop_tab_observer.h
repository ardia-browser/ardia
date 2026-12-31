#pragma once
#include <map>
#include <optional>
#include <string>
#include "content/public/browser/media_player_id.h"
#include "content/public/browser/web_contents.h"
namespace ardia::desktop {
class DesktopTabObserver {
 public:
  ~DesktopTabObserver() {
    auto& all = All();
    for (auto it = all.begin(); it != all.end(); ) {
      if (it->second == this) it = all.erase(it);
      else ++it;
    }
  }
  static DesktopTabObserver* FromWebContents(content::WebContents* wc) {
    auto it = All().find(wc);
    return it == All().end() ? nullptr : it->second;
  }
  static std::map<content::WebContents*, DesktopTabObserver*>& All() {
    static std::map<content::WebContents*, DesktopTabObserver*> map;
    return map;
  }
  static int TabIdOf(content::WebContents* wc) { return wc ? wc->tab_id_ : -1; }
  const std::string& key() const { return key_; }
  const std::string& profile_name() const { return profile_name_; }
  void set_profile_name(std::string name) { profile_name_ = std::move(name); }
  bool OnlyShowedOpeningBlank() const { return false; }
  void ResolveUnresponsive(bool terminate) { resolution = terminate; }
  std::optional<bool> resolution;
  void SendZoom(bool) {}
  void NoteNavigation() { ++note_navigation_calls_; }
  std::optional<content::MediaPlayerId> heard_player() const { return heard_player_; }
  bool media_session_active() const { return media_active_; }
  bool media_session_playing() const { return media_active_ && media_playing_; }
  bool media_session_has_video() const { return media_active_ && media_has_video_; }
  bool media_session_controllable() const { return media_active_ && media_controllable_; }
  std::string key_;
  std::string profile_name_;
  int note_navigation_calls_ = 0;
  std::optional<content::MediaPlayerId> heard_player_;
  bool media_active_ = false;
  bool media_playing_ = false;
  bool media_has_video_ = false;
  bool media_controllable_ = false;
};
}
