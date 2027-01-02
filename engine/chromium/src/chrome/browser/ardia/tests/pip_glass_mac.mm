// Copyright 2026 Ardia. Apache-2.0.

#import <Cocoa/Cocoa.h>
#import <objc/message.h>
#import <objc/runtime.h>

#include <cmath>
#include <cstdio>

#include "chrome/browser/ardia/pip/ac_pip_glass_controls_mac.h"
#include "chrome/browser/ardia/pip/ac_pip_glass_mac.h"

@interface PipTestWindow : NSWindow
@end

NSPoint pointer = NSZeroPoint;

@implementation PipTestWindow
- (NSPoint)mouseLocationOutsideOfEventStream {
  return pointer;
}
@end

@interface ClaimsClicks : NSView
@end

@implementation ClaimsClicks
- (NSView*)hitTest:(NSPoint)point {
  return self;
}
@end

int failures = 0;

void Expect(bool condition, const char* what) {
  if (!condition) {
    std::fprintf(stderr, "%s\n", what);
    ++failures;
  }
}

BOOL HasActiveAppearance(NSWindow* window) {
  return reinterpret_cast<BOOL (*)(id, SEL)>(objc_msgSend)(
      window, NSSelectorFromString(@"_hasActiveAppearance"));
}

void CollectGlass(NSView* view, NSMutableArray<NSView*>* found) {
  if ([view isKindOfClass:NSClassFromString(@"NSGlassEffectView")]) {
    [found addObject:view];
  }
  for (NSView* child in view.subviews) {
    CollectGlass(child, found);
  }
}

void Send(NSWindow* window, NSEventType type, NSPoint point) {
  [NSApp sendEvent:[NSEvent mouseEventWithType:type
                                      location:point
                                 modifierFlags:0
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:window.windowNumber
                                       context:nil
                                   eventNumber:1
                                    clickCount:1
                                      pressure:1]];
}

NSView* Overlay(NSWindow* window) {
  return window.contentView.subviews.lastObject;
}

void Hover(NSWindow* window, NSPoint point) {
  pointer = point;
  [Overlay(window) mouseMoved:[NSEvent mouseEventWithType:NSEventTypeMouseMoved
                                                 location:point
                                            modifierFlags:0
                                                timestamp:0
                                             windowNumber:window.windowNumber
                                                  context:nil
                                              eventNumber:0
                                               clickCount:0
                                                 pressure:0]];
}

NSUInteger Marked(NSWindow* window, NSString* key) {
  NSUInteger marked = 0;
  for (NSView* control in Overlay(window).subviews) {
    if ([control respondsToSelector:NSSelectorFromString(key)]) {
      marked += [[control valueForKey:key] boolValue];
    }
  }
  return marked;
}

NSInteger AdaptiveAppearance(NSView* view) {
  SEL reader = NSSelectorFromString(@"_adaptiveAppearance");
  if (![view respondsToSelector:reader]) {
    return 1;
  }
  return reinterpret_cast<NSInteger (*)(id, SEL)>(objc_msgSend)(view, reader);
}

NSUInteger AnsweringPresses(NSArray<NSView*>* glass) {
  NSUInteger answering = 0;
  for (NSView* view in glass) {
    answering += [[view valueForKey:@"effectIsInteractive"] boolValue];
  }
  return answering;
}

NSWindow* MakeWindow() {
  return [[PipTestWindow alloc] initWithContentRect:NSMakeRect(0, 0, 437, 245)
                                          styleMask:NSWindowStyleMaskBorderless
                                            backing:NSBackingStoreBuffered
                                              defer:NO];
}

bool HasWhiteGlyph(NSBitmapImageRep* pixels, NSRect button, CGFloat scale) {
  const CGFloat x = NSMidX(button) * scale;
  const CGFloat y = pixels.pixelsHigh - NSMidY(button) * scale;
  const CGFloat inset = NSWidth(button) * scale / 4;
  for (NSInteger row = y - inset; row < y + inset; ++row) {
    for (NSInteger col = x - inset; col < x + inset; ++col) {
      NSColor* color = [[pixels colorAtX:col y:row]
          colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
      if (color.alphaComponent > 0.8 && color.redComponent > 0.8 &&
          color.greenComponent > 0.8 && color.blueComponent > 0.8) {
        return true;
      }
    }
  }
  return false;
}

void CheckButtons(NSWindow* pip, ardia_pip_glass::Material material,
                  BOOL contrast, NSUInteger expected) {
  NSView* root = pip.contentView;
  NSMutableArray<ArdiaPipGlassControl*>* buttons = [NSMutableArray array];
  for (NSView* view in Overlay(pip).subviews) {
    if ([view isKindOfClass:ArdiaPipGlassControl.class]) {
      ArdiaPipGlassControl* button = (ArdiaPipGlassControl*)view;
      [button useMaterial:material contrast:contrast];
      if (!button.hidden) {
        [buttons addObject:button];
      }
    }
  }
  [root layoutSubtreeIfNeeded];
  NSBitmapImageRep* pixels =
      [root bitmapImageRepForCachingDisplayInRect:root.bounds];
  [root cacheDisplayInRect:root.bounds toBitmapImageRep:pixels];
  const CGFloat scale = pip.backingScaleFactor;
  Expect(buttons.count == expected,
         "the resize exercises every visible PiP button");
  for (ArdiaPipGlassControl* button in buttons) {
    const NSRect circle = [button convertRect:button.bounds toView:root];
    NSView* background = [button valueForKey:@"material"];
    Expect(material == ardia_pip_glass::Material::kGlass
               ? [background isKindOfClass:NSClassFromString(@"NSGlassEffectView")]
               : [background isKindOfClass:NSVisualEffectView.class],
           "the button uses the requested material");
    for (NSString* key in
         @[@"material", @"face", @"wash", @"hairline", @"glyph"]) {
      NSView* part = [button valueForKey:key];
      const NSRect frame = [part convertRect:part.bounds toView:root];
      const CGFloat raise = [key isEqualToString:@"glyph"]
                                ? [[button valueForKey:@"glyphRaise"] doubleValue]
                                : 0;
      if (NSIsEmptyRect(frame) ||
          std::abs(NSMidX(frame) - NSMidX(circle)) > 1 / scale ||
          std::abs(NSMidY(frame) - NSMidY(circle) - raise) > 1 / scale) {
        NSLog(@"%@ %@ outside PiP button %@", key, NSStringFromRect(frame),
              NSStringFromRect(circle));
        ++failures;
      }
    }
    Expect(HasWhiteGlyph(pixels, circle, scale),
           "each PiP button contains white symbol pixels");
  }
}

void CheckMaterialChanges() {
  using ardia_pip_glass::Material;
  NSWindow* pip = MakeWindow();
  pip.backgroundColor = NSColor.blackColor;
  auto glass = ArdiaPipGlass::Create(gfx::NativeWindow{pip});
  ArdiaPipGlassState state;
  state.duration = 900;
  state.shown = true;
  state.show_details = true;
  state.animate = false;
  state.playback = ArdiaPipGlassState::Playback::kPlaying;
  const struct {
    NSSize size;
    NSUInteger visible;
  } cases[] = {{{437, 245}, 5}, {{480, 205}, 5}, {{700, 132}, 5},
               {{120, 220}, 3}, {{874, 490}, 5}};
  for (const auto& [size, visible] : cases) {
    [pip setContentSize:size];
    state.width = size.width;
    state.height = size.height;
    glass->Update(state);
    for (BOOL contrast : {NO, YES}) {
      if (@available(macOS 26.0, *)) {
        CheckButtons(pip, Material::kGlass, contrast, visible);
      }
      CheckButtons(pip, Material::kVibrancy, contrast, visible);
    }
  }
}

int main() {
  @autoreleasepool {
    [NSApplication sharedApplication];
    NSWindow* pip = MakeWindow();
    pip.contentView = [[ClaimsClicks alloc] initWithFrame:NSMakeRect(0, 0, 437, 245)];
    NSWindow* other = MakeWindow();
    Expect(!HasActiveAppearance(pip), "a window nobody focused starts inactive");
    std::unique_ptr<ArdiaPipGlass> glass =
        ArdiaPipGlass::Create(gfx::NativeWindow{pip});
    ArdiaPipGlassState state;
    state.width = 437;
    state.height = 245;
    state.duration = 900;
    state.shown = true;
    state.animate = false;
    glass->Update(state);
    Expect(HasActiveAppearance(pip), "the PiP window keeps active glass while another window is key");
    Expect(!HasActiveAppearance(other), "other windows of the same class keep AppKit's answer");
    Expect(class_getInstanceMethod(NSWindow.class, NSSelectorFromString(@"_hasActiveAppearance")) != class_getInstanceMethod(PipTestWindow.class, NSSelectorFromString(@"_hasActiveAppearance")), "only the PiP window's own class answers, not every NSWindow");
    NSMutableArray<NSView*>* views = [NSMutableArray array];
    CollectGlass(pip.contentView, views);
    NSWorkspace* workspace = NSWorkspace.sharedWorkspace;
    const bool glass_expected =
        NSClassFromString(@"NSGlassEffectView") &&
        [NSProcessInfo.processInfo isOperatingSystemAtLeastVersion:{26, 0, 0}] &&
        !workspace.accessibilityDisplayShouldReduceTransparency;
    const NSInteger style =
        workspace.accessibilityDisplayShouldIncreaseContrast ? 0 : 1;
    Expect(!glass_expected || views.count == 5, "only the five buttons sit on glass");
    for (NSView* view in views) {
      Expect([[view valueForKey:@"style"] integerValue] == style, "controls use Clear Liquid Glass");
      Expect([view valueForKey:@"tintColor"] == nil, "the glass is not washed with a tint");
      Expect(AdaptiveAppearance(view) == 1, "glass is built with adaptive appearance off so a re-pinned overlay does not re-dirty layout inside the window's layout pass");
    }
    const NSPoint play = NSMakePoint(218, 122);
    const NSPoint close = NSMakePoint(23, 222);
    const NSPoint backToTab = NSMakePoint(414, 222);
    const NSPoint replay = NSMakePoint(170, 122);
    const NSPoint video = NSMakePoint(110, 60);
    Hover(pip, play);
    Expect(Marked(pip, @"hovered") == 1, "only the button under the pointer lights up");
    Hover(pip, video);
    Expect(Marked(pip, @"hovered") == 0, "the light goes when the pointer leaves the button");
    const bool answers_presses =
        glass_expected &&
        [views.firstObject respondsToSelector:NSSelectorFromString(@"setEffectIsInteractive:")];
    for (const NSPoint& button : {play, close, backToTab}) {
      Send(pip, NSEventTypeLeftMouseDown, button);
      Expect(Marked(pip, @"pressed") == 1, "a press marks one button");
      Expect([[Overlay(pip) valueForKeyPath:@"close.pressed"] boolValue] == NSEqualPoints(button, close),
             "only the top left presses Close");
      Expect([[Overlay(pip) valueForKeyPath:@"backToTab.pressed"] boolValue] == NSEqualPoints(button, backToTab),
             "only the top right presses Back to Tab");
      Expect(!answers_presses || AnsweringPresses(views) == 1, "only the pressed button's glass answers the press");
      Send(pip, NSEventTypeLeftMouseUp, button);
      Expect(Marked(pip, @"pressed") == 0, "letting go ends the press");
    }
    Send(pip, NSEventTypeLeftMouseDown, video);
    Expect(!answers_presses || AnsweringPresses(views) == 0, "a press on the video leaves every button's glass still");
    Send(pip, NSEventTypeLeftMouseUp, video);
    Hover(pip, play);
    state.width = 874;
    state.height = 490;
    glass->Update(state);
    Expect(Marked(pip, @"hovered") == 0, "a button that moves away from a still pointer loses its light");
    state.width = 437;
    state.height = 245;
    glass->Update(state);
    Expect(Marked(pip, @"hovered") == 1, "a button that moves under a still pointer lights up");
    Hover(pip, replay);
    Expect(Marked(pip, @"hovered") == 0, "the hidden skip stays unlit until details appear");
    state.show_details = true;
    glass->Update(state);
    Expect(Marked(pip, @"hovered") == 1, "the skip button under the pointer lights up");
    state.replay = false;
    glass->Update(state);
    Expect(Marked(pip, @"hovered") == 0, "a button that hides under a still pointer loses its light");
    state.replay = true;
    glass->Update(state);
    Expect(Marked(pip, @"hovered") == 1, "a button that appears under a still pointer lights up");
    Hover(pip, play);
    state.shown = false;
    glass->Update(state);
    Expect(Marked(pip, @"hovered") == 0, "hidden controls are not hovered");
    glass.reset();
    Expect(!HasActiveAppearance(pip), "closing the overlay hands the window back to AppKit");
    CheckMaterialChanges();
  }
  if (failures == 0) {
    std::printf("pip glass mac passed\n");
  }
  return failures == 0 ? 0 : 1;
}
