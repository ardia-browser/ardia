from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
PATCHES = REPO / 'engine/patches'
COMPILER = shutil.which('clang++') or shutil.which('g++')

CHROMIUM = {
    'services/media_session/audio_focus_request.h': [
        r'''
  bool IsSuspended() const;

  mojom::AudioFocusRequestStatePtr ToAudioFocusRequestState() const;

''',
    ],
    'services/media_session/audio_focus_manager.h': [
        r'''
  MediaController active_media_controller_;

  mojo::ReceiverSet<mojom::AudioFocusManager, std::unique_ptr<ReceiverContext>>
      receivers_;
''',
    ],
    'services/media_session/audio_focus_request.cc': [
        r'''
void AudioFocusRequest::RequestAudioFocus(
    mojom::MediaSessionInfoPtr session_info,
    mojom::AudioFocusType type,
    RequestAudioFocusCallback callback) {
  SetSessionInfo(std::move(session_info));

  if (session_info_->state == mojom::MediaSessionInfo::SessionState::kActive &&
      owner_->IsSessionOnTopOfAudioFocusStack(id(), type)) {
    std::move(callback).Run();
    return;
  }

  std::unique_ptr<AudioFocusRequest> row =
      owner_->RemoveFocusEntryIfPresent(id());
  DCHECK(row);

  owner_->RequestAudioFocusInternal(std::move(row), type);

  std::move(callback).Run();
}

void AudioFocusRequest::AbandonAudioFocus() {
  owner_->AbandonAudioFocusInternal(id_);
}

void AudioFocusRequest::MediaSessionInfoChanged(
    mojom::MediaSessionInfoPtr info) {
  bool suspended_change =
      (info->state == mojom::MediaSessionInfo::SessionState::kSuspended ||
       IsSuspended()) &&
      info->state != session_info_->state;

  SetSessionInfo(std::move(info));

  if (suspended_change) {
    owner_->EnforceAudioFocus();
  }
}

bool AudioFocusRequest::IsSuspended() const {
  return session_info_->state ==
         mojom::MediaSessionInfo::SessionState::kSuspended;
}
''',
        r'''
void AudioFocusRequest::SetSessionInfo(
    mojom::MediaSessionInfoPtr session_info) {
  bool is_controllable_changed =
      session_info_->is_controllable != session_info->is_controllable;

  session_info_ = std::move(session_info);

  if (is_controllable_changed) {
    owner_->MaybeUpdateActiveSession();
  }
}
''',
    ],
    'services/media_session/audio_focus_manager.cc': [
        r'''
void AudioFocusManager::AbandonAudioFocusInternal(RequestId id) {
  if (audio_focus_stack_.empty())
    return;

  bool was_top_most_session = audio_focus_stack_.back()->id() == id;

  auto row = RemoveFocusEntryIfPresent(id);
  if (!row)
    return;

  EnforceAudioFocus();
  MaybeUpdateActiveSession();

  mojom::AudioFocusRequestStatePtr session_state =
      row->ToAudioFocusRequestState();

  for (const auto& observer : observers_)
    observer->OnFocusLost(session_state.Clone());

  for (auto& holder : source_observers_) {
    if (holder->identity() == row->identity())
      holder->OnFocusLost(session_state.Clone());
  }

  if (!was_top_most_session || audio_focus_stack_.empty())
    return;

  AudioFocusRequest* new_session = audio_focus_stack_.back().get();

  for (const auto& observer : observers_)
    observer->OnFocusGained(new_session->ToAudioFocusRequestState());

  for (auto& holder : source_observers_) {
    if (holder->identity() == new_session->identity())
      holder->OnFocusGained(new_session->ToAudioFocusRequestState());
  }
}
''',
        r'''
void AudioFocusManager::RequestAudioFocusInternal(
    std::unique_ptr<AudioFocusRequest> row,
    mojom::AudioFocusType type) {
  const auto& identity = row->identity();
  row->set_audio_focus_type(type);
  audio_focus_stack_.push_back(std::move(row));

  EnforceAudioFocus();
  MaybeUpdateActiveSession();

  mojom::AudioFocusRequestStatePtr session_state =
      audio_focus_stack_.back()->ToAudioFocusRequestState();
  for (const auto& observer : observers_)
    observer->OnFocusGained(session_state.Clone());

  for (auto& holder : source_observers_) {
    if (holder->identity() == identity)
      holder->OnFocusGained(session_state.Clone());
  }
}

void AudioFocusManager::EnforceAudioFocus() {
  DCHECK_NE(mojom::EnforcementMode::kDefault, enforcement_mode_);
  if (audio_focus_stack_.empty())
    return;

  EnforcementState state;

  for (auto& session : std::views::reverse(audio_focus_stack_)) {
    EnforceSingleSession(session.get(), state);

    switch (session->audio_focus_type()) {
      case mojom::AudioFocusType::kGain:
        state.should_stop = true;
        break;
      case mojom::AudioFocusType::kGainTransient:
        if (!session->IsSuspended())
          state.should_suspend = true;
        break;
      case mojom::AudioFocusType::kGainTransientMayDuck:
        if (!session->IsSuspended())
          state.should_duck = true;
        break;
      case mojom::AudioFocusType::kAmbient:
        break;
    }
  }
}

void AudioFocusManager::MaybeUpdateActiveSession() {
  AudioFocusRequest* active = nullptr;

  for (auto& row : std::views::reverse(audio_focus_stack_)) {
    if (!row->info()->is_controllable ||
        row->info()->ignore_for_active_session) {
      continue;
    }

    active = row.get();
    break;
  }

  if (active) {
    active_media_controller_.SetMediaSession(active);
  } else {
    active_media_controller_.ClearMediaSession();
  }
}
''',
        r'''
std::unique_ptr<AudioFocusRequest> AudioFocusManager::RemoveFocusEntryIfPresent(
    RequestId id) {
  std::unique_ptr<AudioFocusRequest> row;

  for (auto iter = audio_focus_stack_.begin(); iter != audio_focus_stack_.end();
       ++iter) {
    if ((*iter)->id() == id) {
      row.swap((*iter));
      audio_focus_stack_.erase(iter);
      break;
    }
  }

  return row;
}
''',
        r'''
bool AudioFocusManager::IsSessionOnTopOfAudioFocusStack(
    RequestId id,
    mojom::AudioFocusType type) const {
  return !audio_focus_stack_.empty() && audio_focus_stack_.back()->id() == id &&
         audio_focus_stack_.back()->audio_focus_type() == type;
}
''',
    ],
}

STUBS = r'''
#include <cassert>
#include <list>
#include <memory>
#include <optional>
#include <ranges>
#include <utility>
#include <vector>

#define DCHECK(condition) assert(condition)
#define DCHECK_NE(a, b)
#define DCHECK_CALLED_ON_VALID_THREAD(checker)

namespace base {
struct UnguessableToken {
  int value = 0;
  bool operator==(const UnguessableToken&) const = default;
};
}

namespace mojom {
enum class MediaPlaybackState { kPaused, kPlaying };
enum class AudioFocusType { kGain, kGainTransient, kGainTransientMayDuck, kAmbient };
enum class EnforcementMode { kDefault, kNone };
struct MediaSessionInfo {
  enum class SessionState { kActive, kDucking, kSuspended, kInactive };
  SessionState state = SessionState::kInactive;
  MediaPlaybackState playback_state = MediaPlaybackState::kPaused;
  bool is_controllable = false;
  bool ignore_for_active_session = false;
};
using MediaSessionInfoPtr = std::unique_ptr<MediaSessionInfo>;
struct AudioFocusRequestStatePtr {
  AudioFocusRequestStatePtr Clone() const { return {}; }
};
struct AudioFocusManager {};
}

namespace mojo {
template <class Interface, class Context>
struct ReceiverSet {};
}

struct ReceiverContext {};

struct EnforcementState {
  bool should_duck = false;
  bool should_stop = false;
  bool should_suspend = false;
};

struct Observer {
  base::UnguessableToken id;
  const base::UnguessableToken& identity() const { return id; }
  void OnFocusGained(mojom::AudioFocusRequestStatePtr) {}
  void OnFocusLost(mojom::AudioFocusRequestStatePtr) {}
};

struct RequestAudioFocusCallback {
  void Run() {}
};

class AudioFocusManager;

class AudioFocusRequest {
 public:
  AudioFocusRequest(AudioFocusManager* owner, int id, mojom::MediaSessionInfoPtr info)
      : owner_(owner), id_{id}, session_info_(std::move(info)) {}
  void RequestAudioFocus(mojom::MediaSessionInfoPtr, mojom::AudioFocusType, RequestAudioFocusCallback);
  void AbandonAudioFocus();
  void MediaSessionInfoChanged(mojom::MediaSessionInfoPtr);
  mojom::AudioFocusType audio_focus_type() const { return type_; }
  void set_audio_focus_type(mojom::AudioFocusType type) { type_ = type; }
@services/media_session/audio_focus_request.h@
  const mojom::MediaSessionInfoPtr& info() const { return session_info_; }
  const base::UnguessableToken& id() const { return id_; }
  const base::UnguessableToken& identity() const { return identity_; }

 private:
  void SetSessionInfo(mojom::MediaSessionInfoPtr);
  AudioFocusManager* owner_;
  base::UnguessableToken id_;
  base::UnguessableToken identity_;
  mojom::AudioFocusType type_ = mojom::AudioFocusType::kGain;
  mojom::MediaSessionInfoPtr session_info_;
};

struct MediaController {
  AudioFocusRequest* session = nullptr;
  void SetMediaSession(AudioFocusRequest* next) { session = next; }
  void ClearMediaSession() { session = nullptr; }
};

class AudioFocusManager {
 public:
  using RequestId = base::UnguessableToken;
  void RequestAudioFocusInternal(std::unique_ptr<AudioFocusRequest>, mojom::AudioFocusType);
  void AbandonAudioFocusInternal(RequestId);
  void EnforceAudioFocus();
  void EnforceSingleSession(AudioFocusRequest*, const EnforcementState&) {}
  void MaybeUpdateActiveSession();
  std::unique_ptr<AudioFocusRequest> RemoveFocusEntryIfPresent(RequestId);
  bool IsSessionOnTopOfAudioFocusStack(RequestId, mojom::AudioFocusType) const;

@services/media_session/audio_focus_manager.h@
  std::list<std::unique_ptr<AudioFocusRequest>> audio_focus_stack_;
  std::vector<Observer*> observers_;
  std::vector<std::unique_ptr<Observer>> source_observers_;
  mojom::EnforcementMode enforcement_mode_ = mojom::EnforcementMode::kNone;
};

mojom::AudioFocusRequestStatePtr AudioFocusRequest::ToAudioFocusRequestState() const { return {}; }
'''

SCENARIOS = r'''
using State = mojom::MediaSessionInfo::SessionState;
using Playback = mojom::MediaPlaybackState;

mojom::MediaSessionInfoPtr Info(State state, Playback playback, bool controllable = true, bool ignored = false) {
  return std::make_unique<mojom::MediaSessionInfo>(mojom::MediaSessionInfo{state, playback, controllable, ignored});
}
mojom::MediaSessionInfoPtr Playing() { return Info(State::kActive, Playback::kPlaying); }
mojom::MediaSessionInfoPtr Paused() { return Info(State::kSuspended, Playback::kPaused); }

struct Browser {
  AudioFocusManager manager;
  int next_id = 1;

  AudioFocusRequest* Play(bool controllable = true, bool ignored = false) {
    auto request = std::make_unique<AudioFocusRequest>(
        &manager, next_id++, Info(State::kInactive, Playback::kPaused, false, ignored));
    AudioFocusRequest* tab = request.get();
    manager.RequestAudioFocusInternal(std::move(request), mojom::AudioFocusType::kGain);
    tab->MediaSessionInfoChanged(Info(State::kActive, Playback::kPlaying, controllable, ignored));
    return tab;
  }
  void Pause(AudioFocusRequest* tab) { tab->MediaSessionInfoChanged(Paused()); }
  void Resume(AudioFocusRequest* tab) {
    tab->RequestAudioFocus(Paused(), mojom::AudioFocusType::kGain, {});
    tab->MediaSessionInfoChanged(Playing());
  }
  void Close(AudioFocusRequest* tab) { tab->AbandonAudioFocus(); }
  AudioFocusRequest* Keys() { return manager.active_media_controller_.session; }
};

void MusicBehindANewerPausedVideo() {
  Browser browser;
  auto* music = browser.Play();
  auto* video = browser.Play();
  browser.Pause(video);
  assert(browser.Keys() == music && "media keys went to the paused tab");
}

void PausingWithTheKeyKeepsTheKeyOnThatTab() {
  Browser browser;
  auto* music = browser.Play();
  auto* video = browser.Play();
  browser.Pause(video);
  browser.Pause(music);
  assert(browser.Keys() == music && "the next press would start the other tab");
  browser.Resume(music);
  assert(browser.Keys() == music);
}

void TheNewestPlayingTabTakesTheKeys() {
  Browser browser;
  auto* music = browser.Play();
  auto* video = browser.Play();
  assert(browser.Keys() == video);
  browser.Pause(video);
  assert(browser.Keys() == music);
  browser.Resume(video);
  assert(browser.Keys() == video && "a tab that starts playing again takes the keys");
}

void ClosingTheTabWithTheKeysPicksTheNewestLeft() {
  Browser browser;
  auto* first = browser.Play();
  auto* second = browser.Play();
  auto* third = browser.Play();
  browser.Pause(first);
  browser.Pause(second);
  browser.Pause(third);
  browser.Close(browser.Keys());
  assert(browser.Keys() == second);
  browser.Close(second);
  assert(browser.Keys() == first);
  browser.Close(first);
  assert(browser.Keys() == nullptr);
}

void SessionsTheKeysCannotControlAreSkipped() {
  Browser browser;
  auto* music = browser.Play();
  browser.Play(false);
  browser.Play(true, true);
  assert(browser.Keys() == music);
}

void APausedPageThatStillSaysPlayingDoesNotTakeTheKeys() {
  Browser browser;
  auto* stale = browser.Play();
  auto* video = browser.Play();
  stale->MediaSessionInfoChanged(Info(State::kSuspended, Playback::kPlaying));
  browser.Pause(video);
  assert(browser.Keys() == video && "a suspended session counted as playing");
}

enum class Step { kPlay, kPause, kClose, kLoseControls, kGainControls, kSayPlayingWhilePaused };
constexpr int kTabs = 3;
constexpr int kSteps = 6;
constexpr int kDepth = 6;

bool Eligible(AudioFocusRequest* tab) {
  return tab->info()->is_controllable && !tab->info()->ignore_for_active_session;
}

bool Sounding(AudioFocusRequest* tab) {
  return tab->info()->playback_state == Playback::kPlaying && tab->info()->state != State::kSuspended;
}

bool Apply(Browser& browser, AudioFocusRequest* (&tabs)[kTabs], int tab, Step step) {
  AudioFocusRequest*& session = tabs[tab];
  if (step == Step::kPlay) {
    if (!session) session = browser.Play();
    else if (Sounding(session)) return false;
    else browser.Resume(session);
    return true;
  }
  if (!session) return false;
  const bool controllable = session->info()->is_controllable;
  const State state = session->info()->state;
  const Playback playback = session->info()->playback_state;
  switch (step) {
    case Step::kPause:
      if (!Sounding(session)) return false;
      session->MediaSessionInfoChanged(Info(State::kSuspended, Playback::kPaused, controllable));
      break;
    case Step::kClose:
      browser.Close(session);
      session = nullptr;
      break;
    case Step::kLoseControls:
      if (!controllable) return false;
      session->MediaSessionInfoChanged(Info(state, playback, false));
      break;
    case Step::kGainControls:
      if (controllable) return false;
      session->MediaSessionInfoChanged(Info(state, playback, true));
      break;
    case Step::kSayPlayingWhilePaused:
      if (state != State::kSuspended || playback == Playback::kPlaying) return false;
      session->MediaSessionInfoChanged(Info(state, Playback::kPlaying, controllable));
      break;
    case Step::kPlay:
      break;
  }
  return true;
}

int Explore(const std::vector<std::pair<int, Step>>& path) {
  Browser browser;
  AudioFocusRequest* tabs[kTabs] = {};
  int followed = 0;
  for (auto [tab, step] : path) {
    if (!Apply(browser, tabs, tab, step)) return 0;
    AudioFocusRequest* playing = nullptr;
    AudioFocusRequest* kept = nullptr;
    AudioFocusRequest* newest = nullptr;
    for (auto& row : browser.manager.audio_focus_stack_) {
      if (!Eligible(row.get())) continue;
      newest = row.get();
      if (Sounding(row.get())) playing = row.get();
      if (row->id().value == followed) kept = row.get();
    }
    AudioFocusRequest* expected = playing ? playing : kept ? kept : newest;
    assert(browser.Keys() == expected && "media keys are on the wrong tab");
    if (expected) followed = expected->id().value;
  }
  int explored = 1;
  if (path.size() < kDepth) {
    for (int tab = 0; tab < kTabs; ++tab) {
      for (int step = 0; step < kSteps; ++step) {
        auto next = path;
        next.emplace_back(tab, static_cast<Step>(step));
        explored += Explore(next);
      }
    }
  }
  return explored;
}

int main() {
  MusicBehindANewerPausedVideo();
  PausingWithTheKeyKeepsTheKeyOnThatTab();
  TheNewestPlayingTabTakesTheKeys();
  ClosingTheTabWithTheKeysPicksTheNewestLeft();
  SessionsTheKeysCannotControlAreSkipped();
  APausedPageThatStillSaysPlayingDoesNotTakeTheKeys();
  assert(Explore({}) > 10000);
}
'''


def series_patches():
    lines = (line.split() for line in (PATCHES / 'series').read_text().splitlines())
    return [fields[1] for fields in lines if fields and fields[0] == 'chromium']


def hunks(name):
    path, found, hunk = None, [], None
    for line in (PATCHES / name).read_text().splitlines():
        if line.startswith('+++ '):
            path, hunk = line.removeprefix('+++ b/'), None
        elif line.startswith('@@ '):
            hunk = []
            found.append((path, hunk))
        elif line.startswith(('diff ', '--- ')):
            hunk = None
        elif hunk is not None and not line[1:].lstrip().startswith('//'):
            hunk.append(line)
    return found


def block(hunk, sign):
    return ''.join(line[1:] + '\n' for line in hunk if line.startswith((' ', sign)))


def chromium_with_patches():
    sources = {path: ''.join(f'{fragment.strip(chr(10))}\n\n' for fragment in fragments)
               for path, fragments in CHROMIUM.items()}
    touching = set()
    for name in series_patches():
        for path, hunk in hunks(name):
            if path in sources:
                touching.add(name)
                sources[path] = sources[path].replace(block(hunk, '-'), block(hunk, '+'), 1)
    return sources, touching


def program():
    sources, _ = chromium_with_patches()
    stubs = STUBS
    for path, source in sources.items():
        stubs = stubs.replace(f'@{path}@', source)
    bodies = sources['services/media_session/audio_focus_request.cc'] + \
        sources['services/media_session/audio_focus_manager.cc']
    return stubs + bodies + SCENARIOS


class ActiveMediaSessionTests(unittest.TestCase):
    def test_the_windows_engine_accepts_every_patch_to_the_choice(self):
        _, touching = chromium_with_patches()
        accepted = (REPO / 'engine/windows/accepted-patches.txt').read_text().splitlines()
        self.assertEqual(sorted(touching - set(accepted)), [])

    @unittest.skipUnless(COMPILER, 'needs a C++ compiler')
    def test_media_keys_follow_the_tab_that_is_playing(self):
        with tempfile.TemporaryDirectory(prefix='ardia-audio-focus-') as root:
            source, binary = Path(root, 'keys.cc'), Path(root, 'keys')
            source.write_text(program())
            built = subprocess.run([COMPILER, '-std=c++20', '-O1', '-Wall', '-Werror', str(source), '-o', str(binary)],
                                   capture_output=True, text=True)
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(binary)], capture_output=True, text=True, timeout=120)
            self.assertEqual(ran.returncode, 0, ran.stderr)


if __name__ == '__main__':
    unittest.main()
