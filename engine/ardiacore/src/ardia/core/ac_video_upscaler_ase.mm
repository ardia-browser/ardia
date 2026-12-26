// Copyright 2026 Ardia. Apache-2.0.

#include "ardia/core/ac_video_upscaler_ase.h"

#import <Foundation/Foundation.h>
#include <IOKit/IOReturn.h>
#include <dlfcn.h>

#include <mutex>

namespace ardiacore {

namespace {

using AseCreateFn = IOReturn (*)(CFAllocatorRef, CFDictionaryRef, CFTypeRef*);
using AseTransformFn = IOReturn (*)(CFTypeRef,
                                    IOSurfaceRef,
                                    IOSurfaceRef,
                                    CFDictionaryRef,
                                    void*,
                                    void*,
                                    void*,
                                    uint32_t*);

struct AseApi {
  AseCreateFn create = nullptr;
  AseTransformFn transform = nullptr;
  CFStringRef directional_scaling_key = nullptr;
  CFStringRef skip_async_callback_key = nullptr;
  bool available = false;
};

const AseApi& LoadAseApi() {
  static AseApi api;
  static std::once_flag once;
  std::call_once(once, [] {
    void* handle = dlopen(
        "/System/Library/PrivateFrameworks/IOSurfaceAccelerator.framework/"
        "IOSurfaceAccelerator",
        RTLD_LAZY | RTLD_LOCAL);
    if (!handle) {
      return;
    }
    api.create = reinterpret_cast<AseCreateFn>(dlsym(handle, "IOSurfaceAcceleratorCreate"));
    api.transform =
        reinterpret_cast<AseTransformFn>(dlsym(handle, "IOSurfaceAcceleratorTransformSurface"));
    auto* directional = reinterpret_cast<CFStringRef*>(
        dlsym(handle, "kIOSurfaceAcceleratorDirectionalScalingEnable"));
    auto* skip_async = reinterpret_cast<CFStringRef*>(
        dlsym(handle, "kIOSurfaceAcceleratorSkipAsyncCallback"));
    if (!api.create || !api.transform || !directional || !*directional) {
      return;
    }
    api.directional_scaling_key = *directional;
    if (skip_async && *skip_async) {
      api.skip_async_callback_key = *skip_async;
    }
    CFTypeRef probe = nullptr;
    if (api.create(kCFAllocatorDefault, nullptr, &probe) == kIOReturnSuccess && probe) {
      CFRelease(probe);
      api.available = true;
    }
  });
  return api;
}

}

bool AseAvailable() {
  return LoadAseApi().available;
}

base::apple::ScopedCFTypeRef<CFTypeRef> AseCreate() {
  const AseApi& api = LoadAseApi();
  if (!api.available) {
    return base::apple::ScopedCFTypeRef<CFTypeRef>();
  }
  CFTypeRef accelerator = nullptr;
  if (api.create(kCFAllocatorDefault, nullptr, &accelerator) != kIOReturnSuccess ||
      !accelerator) {
    return base::apple::ScopedCFTypeRef<CFTypeRef>();
  }
  return base::apple::ScopedCFTypeRef<CFTypeRef>(accelerator);
}

bool AseTransform(CFTypeRef accelerator, IOSurfaceRef source, IOSurfaceRef destination) {
  const AseApi& api = LoadAseApi();
  if (!api.available || !accelerator || !source || !destination) {
    return false;
  }
  NSMutableDictionary* options = [NSMutableDictionary dictionaryWithCapacity:2];
  options[(__bridge NSString*)api.directional_scaling_key] = @YES;
  if (api.skip_async_callback_key) {
    options[(__bridge NSString*)api.skip_async_callback_key] = @YES;
  }
  const IOReturn status = api.transform(
      accelerator, source, destination, (__bridge CFDictionaryRef)options, nullptr, nullptr,
      nullptr, nullptr);
  return status == kIOReturnSuccess;
}

}
