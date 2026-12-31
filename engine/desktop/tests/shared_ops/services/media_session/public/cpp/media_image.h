#pragma once
#include <vector>
#include "ui/gfx/geometry/size.h"
#include "url/gurl.h"
namespace media_session {
struct MediaImage {
  GURL src;
  std::vector<gfx::Size> sizes;
};
}
