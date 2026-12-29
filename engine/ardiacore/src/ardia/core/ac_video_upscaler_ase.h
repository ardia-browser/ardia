// Copyright 2026 Ardia. Apache-2.0.

#ifndef ARDIA_CORE_AC_VIDEO_UPSCALER_ASE_H_
#define ARDIA_CORE_AC_VIDEO_UPSCALER_ASE_H_

#include <CoreFoundation/CoreFoundation.h>
#include <IOSurface/IOSurfaceRef.h>

#include "base/apple/scoped_cftyperef.h"

namespace ardiacore {

bool AseAvailable();
base::apple::ScopedCFTypeRef<CFTypeRef> AseCreate();
bool AseTransform(CFTypeRef accelerator, IOSurfaceRef source, IOSurfaceRef destination);

}

#endif
