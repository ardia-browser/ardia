#pragma once
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>
#include "base/time/time.h"
#include "mojo/public/cpp/bindings/receiver.h"
#include "services/media_session/public/mojom/media_session.mojom.h"
namespace content {
class RenderFrameHost;
class WebContents;
class MediaSession {
 public:
  using SuspendType = media_session::mojom::MediaSession::SuspendType;
  static MediaSession* GetIfExists(WebContents* wc) {
    auto it = Sessions().find(wc);
    return it == Sessions().end() ? nullptr : it->second;
  }
  static std::map<WebContents*, MediaSession*>& Sessions() {
    static std::map<WebContents*, MediaSession*> map;
    return map;
  }
  void AddObserver(mojo::PendingRemote<media_session::mojom::MediaSessionObserver> obs) {
    observers_.push_back(obs.impl());
  }
  media_session::mojom::MediaSessionInfoPtr GetMediaSessionInfoSync() {
    auto out = std::make_unique<media_session::mojom::MediaSessionInfo>();
    out->state = sync_state_;
    out->playback_state = sync_playback_;
    out->is_controllable = sync_controllable_;
    out->audio_video_states = sync_av_states_;
    return out;
  }
  void Resume(SuspendType) {
    sync_playback_ = media_session::mojom::MediaPlaybackState::kPlaying;
    calls_.emplace_back("resume", 0.0);
  }
  void Suspend(SuspendType) {
    sync_playback_ = media_session::mojom::MediaPlaybackState::kPaused;
    calls_.emplace_back("suspend", 0.0);
  }
  void Stop(SuspendType) {
    if (sync_state_ == media_session::mojom::MediaSessionInfo::SessionState::kInactive) {
      std::abort();
    }
    sync_state_ = media_session::mojom::MediaSessionInfo::SessionState::kInactive;
    sync_playback_ = media_session::mojom::MediaPlaybackState::kPaused;
    calls_.emplace_back("stop", 0.0);
  }
  void NextTrack() { calls_.emplace_back("next", 0.0); }
  void PreviousTrack() { calls_.emplace_back("previous", 0.0); }
  void Seek(base::TimeDelta d) {
    if (d.is_zero()) {
      std::abort();
    }
    calls_.emplace_back("seek", d.InSecondsF());
  }
  void SeekTo(base::TimeDelta d) { calls_.emplace_back("seekTo", d.InSecondsF()); }
  void EnterPictureInPicture() { ++enter_pip_calls_; }
  RenderFrameHost* GetRoutedFrame() { return nullptr; }
  media_session::mojom::MediaSessionInfo::SessionState sync_state_ =
      media_session::mojom::MediaSessionInfo::SessionState::kInactive;
  media_session::mojom::MediaPlaybackState sync_playback_ =
      media_session::mojom::MediaPlaybackState::kPaused;
  bool sync_controllable_ = true;
  std::optional<std::vector<media_session::mojom::MediaAudioVideoState>> sync_av_states_;
  std::vector<media_session::mojom::MediaSessionObserver*> observers_;
  std::vector<std::pair<std::string, double>> calls_;
  int enter_pip_calls_ = 0;
};
}
