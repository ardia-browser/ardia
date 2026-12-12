#ifndef ARDIA_CORE_RENDERER_AC_PICTURE_IN_PICTURE_SCRIPT_H_
#define ARDIA_CORE_RENDERER_AC_PICTURE_IN_PICTURE_SCRIPT_H_

#include <string>

namespace ardiacore {

constexpr char kPictureInPictureCandidates[] =
    "const videos = [...document.querySelectorAll('video')].filter((v) => "
    "v.readyState > 0 && v.clientWidth * v.clientHeight > 0);";

constexpr char kHasPictureInPictureCandidateScript[] =
    "return videos.length > 0;";

constexpr char kPictureInPictureForUserScript[] =
    "videos.sort((a, b) => (b.paused ? 0 : 1) - (a.paused ? 0 : 1) || "
    "b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight);"
    "if (!videos.length) return false;"
    "if (document.pictureInPictureElement === videos[0]) return true;"
    "return videos[0].requestPictureInPicture().then(() => true, () => false);";

inline std::string PictureInPictureScript(const char* body) {
  return std::string("(() => {") + kPictureInPictureCandidates + body + "})()";
}

}

#endif
