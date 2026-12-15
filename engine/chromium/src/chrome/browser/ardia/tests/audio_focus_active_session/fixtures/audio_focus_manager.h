// Copyright 2018 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

class AudioFocusManager {
 public:
  using RequestId = base::UnguessableToken;

  AudioFocusManager();
  ~AudioFocusManager();

 private:
  friend class AudioFocusManagerTest;
  friend class AudioFocusRequest;

  class SourceObserverHolder;

  struct ReceiverContext {
    std::string source_name;

    base::UnguessableToken identity;
  };

  void RequestAudioFocusInternal(std::unique_ptr<AudioFocusRequest>,
                                 mojom::AudioFocusType);
  void AbandonAudioFocusInternal(RequestId);

  void EnforceAudioFocus();

  void MaybeUpdateActiveSession();

  std::unique_ptr<AudioFocusRequest> RemoveFocusEntryIfPresent(RequestId id);

  bool IsSessionOnTopOfAudioFocusStack(RequestId id,
                                       mojom::AudioFocusType type) const;

  MediaController active_media_controller_;

  mojo::ReceiverSet<mojom::AudioFocusManager, std::unique_ptr<ReceiverContext>>
      receivers_;

  mojo::RemoteSet<mojom::AudioFocusObserver> observers_;

  std::vector<std::unique_ptr<SourceObserverHolder>> source_observers_;

  std::list<std::unique_ptr<AudioFocusRequest>> audio_focus_stack_;

  mojom::EnforcementMode enforcement_mode_;

  bool ducking_all_audio_ = false;

  std::optional<base::UnguessableToken> ducking_exempted_request_id_;
};
