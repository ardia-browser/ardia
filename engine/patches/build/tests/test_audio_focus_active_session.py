from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
PATCH = REPO / 'engine/patches/chromium-audio-focus-active-prefers-playing.patch'

UPSTREAM = {
    'audio_focus_manager.cc': r"""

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
""",
    'audio_focus_request.cc': r"""

void AudioFocusRequest::SetSessionInfo(
    mojom::MediaSessionInfoPtr session_info) {
  bool is_controllable_changed =
      session_info_->is_controllable != session_info->is_controllable;

  session_info_ = std::move(session_info);

  if (is_controllable_changed) {
    owner_->MaybeUpdateActiveSession();
  }
}
""",
}

FIXTURE = r"""
#include <cassert>
#include <list>
#include <memory>
#include <optional>
#include <ranges>
#include <utility>

namespace mojom {
enum class MediaPlaybackState { kPaused, kPlaying };
struct MediaSessionInfo {
  bool is_controllable = false;
  bool ignore_for_active_session = false;
  MediaPlaybackState playback_state = MediaPlaybackState::kPaused;
};
using MediaSessionInfoPtr = std::unique_ptr<MediaSessionInfo>;
}

struct AudioFocusManager;
struct AudioFocusRequest {
  AudioFocusRequest(AudioFocusManager* owner, int id) : owner_(owner), id_(id) {}
  const mojom::MediaSessionInfoPtr& info() const { return session_info_; }
  int id() const { return id_; }
  void SetSessionInfo(mojom::MediaSessionInfoPtr session_info);
  void Set(bool playing, bool controllable = true, bool ignored = false) {
    SetSessionInfo(std::make_unique<mojom::MediaSessionInfo>(controllable, ignored,
        playing ? mojom::MediaPlaybackState::kPlaying : mojom::MediaPlaybackState::kPaused));
  }
  AudioFocusManager* owner_;
  int id_;
  mojom::MediaSessionInfoPtr session_info_ = std::make_unique<mojom::MediaSessionInfo>();
};
struct Controller {
  AudioFocusRequest* session = nullptr;
  void SetMediaSession(AudioFocusRequest* next) { session = next; }
  void ClearMediaSession() { session = nullptr; }
};
struct AudioFocusManager {
  void MaybeUpdateActiveSession();
  AudioFocusRequest* Open(int id) {
    audio_focus_stack_.push_back(std::make_unique<AudioFocusRequest>(this, id));
    MaybeUpdateActiveSession();
    return audio_focus_stack_.back().get();
  }
  void Close(AudioFocusRequest* request) {
    audio_focus_stack_.remove_if([=](const auto& row) { return row.get() == request; });
    MaybeUpdateActiveSession();
  }
  int Active() const { return active_media_controller_.session ? active_media_controller_.session->id() : 0; }
  std::list<std::unique_ptr<AudioFocusRequest>> audio_focus_stack_;
  Controller active_media_controller_;
  std::optional<int> active_session_id_;
};

@CODE@

int main() {
  AudioFocusManager manager;
  auto* music = manager.Open(1);
  assert(manager.Active() == 0);
  music->Set(true);
  auto* video = manager.Open(2);
  video->Set(true);
  assert(manager.Active() == 2);
  video->Set(false);
  assert(manager.Active() == 1);
  music->Set(false);
  assert(manager.Active() == 1);
  music->Set(true);
  video->Set(true);
  assert(manager.Active() == 2);
  music->Set(false);
  video->Set(false);
  assert(manager.Active() == 2);

  music->Set(true);
  manager.Open(3)->Set(true, false);
  manager.Open(4)->Set(true, true, true);
  assert(manager.Active() == 1);

  manager.Close(music);
  assert(manager.Active() == 2);
  manager.Close(video);
  assert(manager.Active() == 0);
}
"""


def patched():
    code = []
    for section in PATCH.read_text().split('\n+++ b/services/media_session/')[1:]:
        name, _, body = section.partition('\n')
        text = UPSTREAM.get(name)
        if text is None:
            continue
        for hunk in re.split(r'^@@[^\n]*\n', body.split('\ndiff --git ')[0], flags=re.M)[1:]:
            lines = [line for line in hunk.split('\n') if line]
            before = ''.join(line[1:] + '\n' for line in lines if line[0] in ' -')
            after = ''.join(line[1:] + '\n' for line in lines if line[0] in ' +')
            if text.count(before) != 1:
                raise AssertionError(f"the patch no longer applies to this test's copy of {name}")
            text = text.replace(before, after)
        code.append(text)
    return ''.join(code)


class AudioFocusActiveSessionTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which('clang++') or shutil.which('g++'), 'no C++ compiler')
    def test_now_playing_follows_the_tab_that_is_playing(self):
        with tempfile.TemporaryDirectory() as folder:
            source, program = Path(folder) / 'focus.cc', Path(folder) / 'focus'
            source.write_text(FIXTURE.replace('@CODE@', patched()))
            compiler = shutil.which('clang++') or shutil.which('g++')
            built = subprocess.run([compiler, '-std=c++20', '-Wall', '-Wextra', '-Werror', '-fsanitize=address,undefined',
                                    str(source), '-o', str(program)], capture_output=True, text=True, timeout=120)
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(program)], capture_output=True, text=True, timeout=60)
            self.assertEqual(ran.returncode, 0, ran.stderr)


if __name__ == '__main__':
    unittest.main()
