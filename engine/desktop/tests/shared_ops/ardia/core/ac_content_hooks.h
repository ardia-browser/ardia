#pragma once
inline bool g_ardia_auto_picture_in_picture_off = false;
namespace content {
class WebContents;
bool ArdiaMainFrameHandlesEnterPictureInPicture(WebContents*);
}
