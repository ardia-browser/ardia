#include "stubs.h"

#include <map>

namespace media_session {

#include "services/media_session/audio_focus_manager.h"

class AudioFocusManager::SourceObserverHolder {
 public:
  const base::UnguessableToken& identity() const { return identity_; }
  void OnFocusGained(mojom::AudioFocusRequestStatePtr) {}
  void OnFocusLost(mojom::AudioFocusRequestStatePtr) {}

 private:
  base::UnguessableToken identity_;
};

#include "services/media_session/audio_focus_manager.cc"
#include "services/media_session/audio_focus_request.cc"

AudioFocusManager::AudioFocusManager() = default;
AudioFocusManager::~AudioFocusManager() = default;

void AudioFocusManager::EnforceAudioFocus() {}

class AudioFocusManagerTest {
 public:
  using State = mojom::MediaSessionInfo::SessionState;
  using Playback = mojom::MediaPlaybackState;

  struct Tab {
    std::string name;
    AudioFocusRequest* request = nullptr;
  };

  AudioFocusManagerTest() : weak_manager_(&manager_) {}

  Tab* Open(const std::string& name) {
    auto request = std::make_unique<AudioFocusRequest>(
        weak_manager_,
        Info(State::kInactive, Playback::kPaused, false, false),
        mojom::AudioFocusType::kGain, base::UnguessableToken::Create());
    tabs_.push_back(std::make_unique<Tab>());
    Tab* tab = tabs_.back().get();
    tab->name = name;
    tab->request = request.get();
    names_[request.get()] = name;
    manager_.RequestAudioFocusInternal(std::move(request),
                                       mojom::AudioFocusType::kGain);
    return tab;
  }

  void Play(Tab* tab) {
    if (tab->request->info()->state != State::kInactive) {
      tab->request->RequestAudioFocus(
          Info(State::kSuspended, Playback::kPaused, true, false),
          mojom::AudioFocusType::kGain, base::OnceCallback<void()>());
    }
    tab->request->MediaSessionInfoChanged(
        Info(State::kActive, Playback::kPlaying, true, false));
  }

  void Pause(Tab* tab) {
    tab->request->MediaSessionInfoChanged(
        Info(State::kSuspended, Playback::kPaused, true, false));
  }

  void PlayWith(Tab* tab, bool controllable, bool ignored) {
    tab->request->MediaSessionInfoChanged(
        Info(State::kActive, Playback::kPlaying, controllable, ignored));
  }

  void Close(Tab* tab) { tab->request->AbandonAudioFocus(); }

  std::string Active() const {
    AudioFocusRequest* active = manager_.active_media_controller_.session();
    if (!active) {
      return "nothing";
    }
    return names_.at(active);
  }

  int Changes() const {
    return manager_.active_media_controller_.session_changes();
  }

 private:
  static mojom::MediaSessionInfoPtr Info(State state,
                                         Playback playback,
                                         bool controllable,
                                         bool ignored) {
    auto info = std::make_unique<mojom::MediaSessionInfo>();
    info->state = state;
    info->playback_state = playback;
    info->is_controllable = controllable;
    info->ignore_for_active_session = ignored;
    return info;
  }

  AudioFocusManager manager_;
  base::WeakPtr<AudioFocusManager> weak_manager_;
  std::vector<std::unique_ptr<Tab>> tabs_;
  std::map<AudioFocusRequest*, std::string> names_;
};

}

namespace {

using media_session::AudioFocusManagerTest;

int g_failures = 0;

void Expect(const AudioFocusManagerTest& test,
            const char* scenario,
            const char* step,
            const std::string& expected) {
  std::string actual = test.Active();
  if (actual == expected) {
    return;
  }
  ++g_failures;
  std::fprintf(stderr,
               "FAIL %s, %s: Now Playing follows '%s', expected '%s'\n",
               scenario, step, actual.c_str(), expected.c_str());
}

void a_paused_tab_opened_later_does_not_hide_a_playing_one() {
  const char* scenario = "a_paused_tab_opened_later_does_not_hide_a_playing_one";
  AudioFocusManagerTest test;
  auto* music = test.Open("YouTube Music");
  test.Play(music);
  Expect(test, scenario, "music alone", "YouTube Music");

  auto* video = test.Open("YouTube video");
  test.Play(video);
  Expect(test, scenario, "video starts after the music", "YouTube video");

  test.Pause(video);
  Expect(test, scenario, "video paused while the music plays", "YouTube Music");
}

void the_active_session_follows_play_and_pause_toggles() {
  const char* scenario = "the_active_session_follows_play_and_pause_toggles";
  AudioFocusManagerTest test;
  auto* music = test.Open("YouTube Music");
  test.Play(music);
  auto* video = test.Open("YouTube video");
  test.Play(video);
  test.Pause(video);
  Expect(test, scenario, "video paused", "YouTube Music");

  test.Play(video);
  Expect(test, scenario, "video resumed", "YouTube video");

  test.Pause(video);
  Expect(test, scenario, "video paused again", "YouTube Music");

  test.Pause(music);
  Expect(test, scenario, "both paused, music was playing last", "YouTube Music");

  test.Play(music);
  Expect(test, scenario, "music resumed", "YouTube Music");

  test.Play(video);
  Expect(test, scenario, "both playing, video is newer", "YouTube video");

  test.Pause(music);
  Expect(test, scenario, "music paused while the video plays", "YouTube video");

  test.Pause(video);
  Expect(test, scenario, "both paused, video was playing last", "YouTube video");
}

void a_single_tab_stays_active_through_play_pause_and_resume() {
  const char* scenario = "a_single_tab_stays_active_through_play_pause_and_resume";
  AudioFocusManagerTest test;
  auto* tab = test.Open("Only tab");
  Expect(test, scenario, "opened, not playing yet", "nothing");

  test.Play(tab);
  Expect(test, scenario, "playing", "Only tab");

  test.Pause(tab);
  Expect(test, scenario, "paused", "Only tab");

  test.Play(tab);
  Expect(test, scenario, "resumed", "Only tab");
}

void the_newest_playing_tab_wins_and_hands_over_when_it_stops() {
  const char* scenario =
      "the_newest_playing_tab_wins_and_hands_over_when_it_stops";
  AudioFocusManagerTest test;
  auto* first = test.Open("first");
  test.Play(first);
  auto* second = test.Open("second");
  test.Play(second);
  auto* third = test.Open("third");
  test.Play(third);
  Expect(test, scenario, "three playing", "third");

  test.Close(third);
  Expect(test, scenario, "third closed", "second");

  test.Pause(second);
  Expect(test, scenario, "second paused", "first");
}

void a_closed_active_tab_hands_over_to_the_newest_controllable_one() {
  const char* scenario =
      "a_closed_active_tab_hands_over_to_the_newest_controllable_one";
  AudioFocusManagerTest test;
  auto* music = test.Open("YouTube Music");
  test.Play(music);
  auto* video = test.Open("YouTube video");
  test.Play(video);
  test.Pause(video);
  Expect(test, scenario, "video paused", "YouTube Music");

  test.Close(music);
  Expect(test, scenario, "music closed", "YouTube video");

  test.Close(video);
  Expect(test, scenario, "video closed", "nothing");
}

void sessions_that_cannot_be_controlled_or_are_ignored_are_never_active() {
  const char* scenario =
      "sessions_that_cannot_be_controlled_or_are_ignored_are_never_active";
  AudioFocusManagerTest test;
  auto* music = test.Open("YouTube Music");
  test.Play(music);
  auto* one_shot = test.Open("one-shot sound");
  test.PlayWith(one_shot, false, false);
  Expect(test, scenario, "uncontrollable playing tab", "YouTube Music");

  auto* web_app = test.Open("web app");
  test.PlayWith(web_app, true, true);
  Expect(test, scenario, "ignored playing tab", "YouTube Music");
}

void an_unchanged_choice_does_not_rebind_the_controller() {
  const char* scenario = "an_unchanged_choice_does_not_rebind_the_controller";
  AudioFocusManagerTest test;
  auto* music = test.Open("YouTube Music");
  test.Play(music);
  auto* video = test.Open("YouTube video");
  test.Play(video);
  test.Pause(video);
  Expect(test, scenario, "video paused", "YouTube Music");

  int before = test.Changes();
  test.Play(video);
  test.Pause(video);
  test.Pause(music);
  if (test.Changes() != before + 2) {
    ++g_failures;
    std::fprintf(stderr,
                 "FAIL %s: the controller changed session %d times, expected "
                 "2 (to the video and back to the music)\n",
                 scenario, test.Changes() - before);
  }
}

}

int main() {
  a_paused_tab_opened_later_does_not_hide_a_playing_one();
  the_active_session_follows_play_and_pause_toggles();
  a_single_tab_stays_active_through_play_pause_and_resume();
  the_newest_playing_tab_wins_and_hands_over_when_it_stops();
  a_closed_active_tab_hands_over_to_the_newest_controllable_one();
  sessions_that_cannot_be_controlled_or_are_ignored_are_never_active();
  an_unchanged_choice_does_not_rebind_the_controller();
  if (g_failures != 0) {
    std::fprintf(stderr, "%d audio focus scenario checks failed\n", g_failures);
    return 1;
  }
  std::printf("audio focus active session scenarios passed\n");
  return 0;
}
