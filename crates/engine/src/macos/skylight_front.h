#pragma once

#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <dlfcn.h>

namespace ardia_skylight {

inline CGError BringWindowForward(NSWindow *window) {
  if (!window || window.windowNumber <= 0) return kCGErrorIllegalArgument;
  typedef CGError (*BringsOneWindowForward)(ProcessSerialNumber *, uint32_t, uint32_t);
  static const auto bringForward = (BringsOneWindowForward)dlsym(RTLD_DEFAULT, "_SLPSSetFrontProcessWithOptions");
  static const uint32_t kUserGenerated = 0x200;
  ProcessSerialNumber process;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
  const BOOL known = GetCurrentProcess(&process) == noErr;
#pragma clang diagnostic pop
  return bringForward && known ? bringForward(&process, (uint32_t)window.windowNumber, kUserGenerated)
                               : kCGErrorCannotComplete;
}

}
