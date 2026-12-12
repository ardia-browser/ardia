#pragma once

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <list>
#include <memory>
#include <optional>
#include <ranges>
#include <string>
#include <utility>
#include <vector>

#define DCHECK(condition)                                         \
  do {                                                            \
    if (!(condition)) {                                           \
      std::fprintf(stderr, "DCHECK failed: %s\n", #condition);    \
      std::abort();                                               \
    }                                                             \
  } while (false)

namespace base {

class UnguessableToken {
 public:
  UnguessableToken() = default;

  static UnguessableToken Create() { return UnguessableToken(++Counter()); }
  static UnguessableToken Null() { return UnguessableToken(); }

  bool is_empty() const { return value_ == 0; }
  uint64_t value() const { return value_; }

  bool operator==(const UnguessableToken&) const = default;

 private:
  explicit UnguessableToken(uint64_t value) : value_(value) {}

  static uint64_t& Counter() {
    static uint64_t counter = 0;
    return counter;
  }

  uint64_t value_ = 0;
};

template <typename T>
class WeakPtr {
 public:
  WeakPtr() = default;
  explicit WeakPtr(T* pointer) : pointer_(pointer) {}

  T* operator->() const { return pointer_; }

 private:
  T* pointer_ = nullptr;
};

template <typename Signature>
class OnceCallback;

template <>
class OnceCallback<void()> {
 public:
  OnceCallback() = default;
  OnceCallback(std::function<void()> function)
      : function_(std::move(function)) {}

  void Run() && {
    if (function_) {
      function_();
    }
  }

 private:
  std::function<void()> function_;
};

}

namespace mojo {

template <typename Interface>
class RemoteSet {
 public:
  auto begin() const { return remotes_.begin(); }
  auto end() const { return remotes_.end(); }

 private:
  std::vector<std::unique_ptr<Interface>> remotes_;
};

template <typename Interface, typename Context>
class ReceiverSet {};

}

namespace media_session {

class AudioFocusManager;
class AudioFocusRequest;

namespace mojom {

enum class MediaPlaybackState { kPaused, kPlaying };

enum class EnforcementMode { kNone, kSingleSession };

enum class AudioFocusType {
  kGain,
  kGainTransient,
  kGainTransientMayDuck,
  kAmbient,
};

struct MediaSessionInfo {
  enum class SessionState { kActive, kDucking, kSuspended, kInactive };

  SessionState state = SessionState::kInactive;
  MediaPlaybackState playback_state = MediaPlaybackState::kPaused;
  bool is_controllable = false;
  bool ignore_for_active_session = false;
};

using MediaSessionInfoPtr = std::unique_ptr<MediaSessionInfo>;

class AudioFocusManager;

class AudioFocusRequestStatePtr {
 public:
  AudioFocusRequestStatePtr Clone() const { return AudioFocusRequestStatePtr(); }
};

class AudioFocusObserver {
 public:
  void OnFocusGained(AudioFocusRequestStatePtr) {}
  void OnFocusLost(AudioFocusRequestStatePtr) {}
};

}

class MediaController {
 public:
  void SetMediaSession(AudioFocusRequest* session) {
    if (session_ == session) {
      return;
    }
    session_ = session;
    ++session_changes_;
  }

  void ClearMediaSession() { session_ = nullptr; }

  AudioFocusRequest* session() const { return session_; }
  int session_changes() const { return session_changes_; }

 private:
  AudioFocusRequest* session_ = nullptr;
  int session_changes_ = 0;
};

class AudioFocusRequest {
 public:
  using RequestAudioFocusCallback = base::OnceCallback<void()>;

  AudioFocusRequest(base::WeakPtr<AudioFocusManager> owner,
                    mojom::MediaSessionInfoPtr session_info,
                    mojom::AudioFocusType audio_focus_type,
                    const base::UnguessableToken& id)
      : session_info_(std::move(session_info)),
        audio_focus_type_(audio_focus_type),
        id_(id),
        identity_(base::UnguessableToken::Create()),
        owner_(owner) {}

  void RequestAudioFocus(mojom::MediaSessionInfoPtr session_info,
                         mojom::AudioFocusType type,
                         RequestAudioFocusCallback callback);
  void AbandonAudioFocus();
  void MediaSessionInfoChanged(mojom::MediaSessionInfoPtr info);

  mojom::AudioFocusType audio_focus_type() const { return audio_focus_type_; }
  void set_audio_focus_type(mojom::AudioFocusType type) {
    audio_focus_type_ = type;
  }

  bool IsSuspended() const;

  mojom::AudioFocusRequestStatePtr ToAudioFocusRequestState() const {
    return mojom::AudioFocusRequestStatePtr();
  }

  const mojom::MediaSessionInfoPtr& info() const { return session_info_; }
  const base::UnguessableToken& id() const { return id_; }
  const base::UnguessableToken& identity() const { return identity_; }

 private:
  void SetSessionInfo(mojom::MediaSessionInfoPtr session_info);

  mojom::MediaSessionInfoPtr session_info_;
  mojom::AudioFocusType audio_focus_type_;
  base::UnguessableToken const id_;
  base::UnguessableToken const identity_;
  const base::WeakPtr<AudioFocusManager> owner_;
};

}
