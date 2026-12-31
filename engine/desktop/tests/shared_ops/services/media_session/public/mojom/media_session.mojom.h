#pragma once
#include <memory>
#include <optional>
#include <vector>
#include "base/containers/flat_map.h"
#include "services/media_session/public/cpp/media_image.h"
#include "services/media_session/public/cpp/media_metadata.h"
#include "services/media_session/public/cpp/media_position.h"
namespace media_session::mojom {
enum class MediaSessionAction {
  kPlay, kPause, kPreviousTrack, kNextTrack, kSeekBackward, kSeekForward,
  kSkipAd, kStop, kSeekTo, kScrubTo, kEnterPictureInPicture,
  kExitPictureInPicture, kSwitchAudioDevice, kToggleMicrophone, kToggleCamera,
  kHangUp, kRaise, kSetMute, kPreviousSlide, kNextSlide,
  kEnterAutoPictureInPicture, kSaveVideoFrame,
};
enum class MediaPlaybackState { kPaused, kPlaying };
enum class MediaAudioVideoState { kDeprecatedUnknown, kAudioOnly, kAudioVideo, kVideoOnly };
enum class MediaSessionImageType { kArtwork, kSourceIcon, kChapter };
struct MediaSession {
  enum class SuspendType { kSystem, kUI, kContent };
};
struct MediaSessionInfo {
  enum class SessionState { kActive, kDucking, kSuspended, kInactive };
  SessionState state = SessionState::kInactive;
  bool is_controllable = false;
  MediaPlaybackState playback_state = MediaPlaybackState::kPaused;
  std::optional<std::vector<MediaAudioVideoState>> audio_video_states;
};
using MediaSessionInfoPtr = std::unique_ptr<MediaSessionInfo>;
class MediaSessionObserver {
 public:
  virtual ~MediaSessionObserver() = default;
  virtual void MediaSessionInfoChanged(MediaSessionInfoPtr info) = 0;
  virtual void MediaSessionMetadataChanged(const std::optional<media_session::MediaMetadata>& metadata) = 0;
  virtual void MediaSessionActionsChanged(const std::vector<MediaSessionAction>& actions) = 0;
  virtual void MediaSessionImagesChanged(
      const base::flat_map<MediaSessionImageType, std::vector<media_session::MediaImage>>& images) = 0;
  virtual void MediaSessionPositionChanged(const std::optional<media_session::MediaPosition>& position) = 0;
};
}
