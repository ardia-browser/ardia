#pragma once
#include <string>
namespace media_session {
struct MediaMetadata {
  std::u16string title;
  std::u16string artist;
  std::u16string album;
};
}
