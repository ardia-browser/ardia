#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>
#include <atomic>
#include <dlfcn.h>
#include <mach/mach.h>
#include <pthread.h>
#include <map>
#include <mutex>
#include <string>
#include <thread>
static std::string at;
static std::map<std::string, int> calls;
static NSString* __strong misplaced;
static NSView* Web(NSView* in) { if (!in || in.hiddenOrHasHiddenAncestor) return nil; if ([in isKindOfClass:WKWebView.class]) return in; for (NSView* sub in in.subviews) if (NSView* one = Web(sub)) return one; return nil; }
static NSView* Shown() { for (NSWindow* window in NSApp.orderedWindows) if (window.visible) if (NSView* one = Web(window.contentView.superview ?: window.contentView)) return one; return nil; }
static void Count(Class in, SEL name) {
  Method method = class_getInstanceMethod(in, name);
  if (!method) return;
  IMP was = method_getImplementation(method);
  IMP now = imp_implementationWithBlock(^(NSView* self, NSEvent* event) { ++calls[std::string(object_getClassName(self)) + " " + sel_getName(name)]; ((void (*)(id, SEL, NSEvent*))was)(self, name, event); });
  if (!class_addMethod(in, name, now, method_getTypeEncoding(method))) method_setImplementation(method, now);
}
static CGPoint ToScreen(double x, double y) {
  __block CGPoint out;
  dispatch_sync(dispatch_get_main_queue(), ^{
    NSView* web = Shown();
    const NSRect box = web.bounds;
    const NSPoint in = [web convertPoint:NSMakePoint(x, web.isFlipped ? y : NSHeight(box) - y) toView:nil];
    const NSPoint screen = [web.window convertPointToScreen:in];
    out = CGPointMake(screen.x, NSMaxY(NSScreen.screens.firstObject.frame) - screen.y);
  });
  return out;
}
static void Mouse(CGEventType type, CGPoint point) { CGEventRef event = CGEventCreateMouseEvent(nullptr, type, point, kCGMouseButtonLeft); CGEventPost(kCGHIDEventTap, event); CFRelease(event); }
typedef void (*Place)(CGEventRef, CGPoint);
static int number;
static std::atomic<int> held;
static NSMutableArray* __strong sentAt;
static void Post(NSEventType type, double x, double y, double lastX) {
  dispatch_sync(dispatch_get_main_queue(), ^{
    static Place place = (Place)dlsym(RTLD_DEFAULT, "CGEventSetWindowLocation");
    NSView* web = Shown();
    NSWindow* window = web.window;
    const NSPoint in = [web convertPoint:NSMakePoint(x, web.isFlipped ? y : NSHeight(web.bounds) - y) toView:nil];
    const NSPoint screen = [window convertPointToScreen:in];
    const CGPoint global = CGPointMake(screen.x, NSMaxY(NSScreen.screens.firstObject.frame) - screen.y);
    CGEventRef event = CGEventCreateMouseEvent(nullptr, (CGEventType)type, global, kCGMouseButtonLeft);
    if (type == NSEventTypeLeftMouseDown) { ++number; held = 1; }
    if (type == NSEventTypeLeftMouseUp) held = 0;
    CGEventSetIntegerValueField(event, (CGEventField)51, window.windowNumber);
    CGEventSetIntegerValueField(event, kCGMouseEventWindowUnderMousePointer, window.windowNumber);
    CGEventSetIntegerValueField(event, kCGMouseEventWindowUnderMousePointerThatCanHandleThisEvent, window.windowNumber);
    CGEventSetIntegerValueField(event, kCGMouseEventNumber, number);
    CGEventSetIntegerValueField(event, kCGMouseEventClickState, type == NSEventTypeMouseMoved ? 0 : 1);
    CGEventSetIntegerValueField(event, kCGMouseEventDeltaX, (int64_t)(x - lastX));
    CGEventSetDoubleValueField(event, kCGMouseEventPressure, type == NSEventTypeLeftMouseUp || type == NSEventTypeMouseMoved ? 0 : 1);
    CGEventSetTimestamp(event, clock_gettime_nsec_np(CLOCK_UPTIME_RAW));
    if (place) place(event, CGPointMake(in.x, NSHeight(window.frame) - in.y));
    NSEvent* made = [NSEvent eventWithCGEvent:event];
    if (!misplaced && (made.window != window || fabs(made.locationInWindow.x - in.x) > 1 || fabs(made.locationInWindow.y - in.y) > 1)) misplaced = [NSString stringWithFormat:@"window %d, %@ instead of %@", made.window == window, NSStringFromPoint(made.locationInWindow), NSStringFromPoint(in)];
    if (getenv("F6_LOCKED") && type == NSEventTypeMouseMoved) [web mouseMoved:made]; else if (getenv("F6_LOCKED")) [window sendEvent:made]; else [NSApp postEvent:made atStart:NO];
    CFRelease(event);
  });
}
static void Drag(NSDictionary* what) {
  const double x = [what[@"x"] doubleValue], y = [what[@"y"] doubleValue], to = [what[@"to"] doubleValue];
  const int steps = [what[@"steps"] intValue], pause = [what[@"ms"] intValue] * 1000;
  const bool real = [what[@"real"] boolValue];
  double last = x;
  sentAt = [NSMutableArray new];
  auto go = [&](CGEventType cg, NSEventType ns, double px) { if (real) Mouse(cg, ToScreen(px, y)); else Post(ns, px, y, last); last = px; };
  for (int i = 0; i < 4; i++) { go(kCGEventMouseMoved, NSEventTypeMouseMoved, x - 8 + i * 2); usleep(20000); }
  go(kCGEventLeftMouseDown, NSEventTypeLeftMouseDown, x);
  usleep(pause);
  for (int i = 1; i <= steps; i++) { [sentAt addObject:@(NSDate.date.timeIntervalSince1970 * 1000)]; go(kCGEventLeftMouseDragged, NSEventTypeLeftMouseDragged, x + (to - x) * i / steps); usleep(pause); }
  go(kCGEventLeftMouseUp, NSEventTypeLeftMouseUp, to);
}
static NSMutableDictionary* Read() {
  NSMutableDictionary* out = [NSMutableDictionary new];
  NSView* web = Shown();
  out[@"web"] = web ? @(object_getClassName(web)) : @"none"; out[@"key"] = @(web.window.keyWindow); out[@"active"] = @(NSApp.active);
  out[@"size"] = @[ @(web.bounds.size.width), @(web.bounds.size.height) ];
  NSMutableDictionary* all = [NSMutableDictionary new]; for (auto& [k, n] : calls) all[@(k.c_str())] = @(n); out[@"calls"] = all;
  NSMutableArray* above = [NSMutableArray new];
  if (web) { NSPoint middle = [web convertPoint:NSMakePoint(NSMidX(web.bounds), NSMidY(web.bounds)) toView:nil]; NSView* root = web.window.contentView.superview; for (NSView* up = [root hitTest:middle]; up && above.count < 6; up = up.superview) [above addObject:@(object_getClassName(up))]; }
  if (sentAt) out[@"sent"] = sentAt;
  out[@"hit"] = above; if (misplaced) out[@"misplaced"] = misplaced;
  NSMutableArray* gestures = [NSMutableArray new]; for (NSGestureRecognizer* one in web.gestureRecognizers) [gestures addObject:[NSString stringWithFormat:@"%s%@", object_getClassName(one), one.enabled ? @"" : @" off"]]; out[@"gestures"] = @([gestures count]); out[@"mouse"] = [gestures filteredArrayUsingPredicate:[NSPredicate predicateWithFormat:@"SELF CONTAINS 'Mouse'"]];
  return out;
}
static std::mutex notes;
static NSMutableArray* __strong noted;
static double Wall() { return NSDate.date.timeIntervalSince1970 * 1000; }
static void Note(NSString* what) { std::lock_guard<std::mutex> hold(notes); if (!noted) noted = [NSMutableArray new]; if (noted.count < 3000) [noted addObject:@[ @(Wall()), what ]]; }
static void Watch(Class in, const char* name) {
  SEL sel = sel_registerName(name);
  Method method = class_getInstanceMethod(in, sel);
  if (!method) return;
  IMP was = method_getImplementation(method);
  const int count = (int)method_getNumberOfArguments(method) - 2;
  const std::string label = std::string(class_getName(in)) + " " + name;
  class_replaceMethod(in, sel, imp_implementationWithBlock(^void*(id self, void* a, void* b, void* c, void* d, void* e) {
    NSString* extra = @"";
    if (count && strstr(name, "evaluate")) { NSString* code = (__bridge NSString*)a; extra = [[code substringToIndex:MIN(code.length, 90)] stringByReplacingOccurrencesOfString:@"\n" withString:@" "]; }
    const double from = Wall();
    void* out = ((void* (*)(id, SEL, void*, void*, void*, void*, void*))was)(self, sel, a, b, c, d, e);
    Note([NSString stringWithFormat:@"%s took %.0f ms %@", label.c_str(), Wall() - from, extra]);
    return out;
  }), method_getTypeEncoding(method));
}
static void Timeline() {
  for (const char* name : {"evaluateJavaScript:completionHandler:", "evaluateJavaScript:inFrame:inContentWorld:completionHandler:", "takeSnapshotWithConfiguration:completionHandler:", "setPageZoom:", "setUnderPageBackgroundColor:", "viewDidChangeEffectiveAppearance", "_setPageMuted:"}) Watch(WKWebView.class, name);
  for (const char* name : {"addUserScript:", "removeAllUserScripts", "addContentRuleList:", "removeContentRuleList:", "removeAllContentRuleLists"}) Watch(WKUserContentController.class, name);
  static thread_t mainThread;
  mainThread = pthread_mach_thread_np(pthread_self());
  static uintptr_t stackTop, stackLow;
  stackTop = (uintptr_t)pthread_get_stackaddr_np(pthread_self());
  stackLow = stackTop - pthread_get_stacksize_np(pthread_self());
  static std::atomic<double> beat;
  beat = Wall();
  dispatch_async(dispatch_get_main_queue(), ^{ [NSTimer scheduledTimerWithTimeInterval:0.01 repeats:YES block:^(NSTimer*) { beat = Wall(); }]; });
  std::thread([] {
    int shown = 0;
    for (;;) {
      usleep(10000);
      if (Wall() - beat < 45 || shown > 400) continue;
      uintptr_t frames[90];
      int count = 0;
      if (thread_suspend(mainThread)) continue;
      arm_thread_state64_t state;
      mach_msg_type_number_t size = ARM_THREAD_STATE64_COUNT;
      if (!thread_get_state(mainThread, ARM_THREAD_STATE64, (thread_state_t)&state, &size)) {
        frames[count++] = arm_thread_state64_get_pc(state);
        uintptr_t fp = arm_thread_state64_get_fp(state);
        while (count < 90 && fp > stackLow && fp + 16 < stackTop && !(fp & 7)) { const uintptr_t* at = (const uintptr_t*)fp; frames[count++] = at[1] & 0x0000ffffffffffffull; if (at[0] <= fp) break; fp = at[0]; }
      }
      thread_resume(mainThread);
      ++shown;
      std::string line;
      for (int i = 0; i < count; i++) { Dl_info in; if (!dladdr((void*)frames[i], &in) || !in.dli_fname) continue; const char* image = strrchr(in.dli_fname, '/'); char at_[64]; snprintf(at_, sizeof at_, "+0x%lx", frames[i] - (uintptr_t)in.dli_fbase); line += std::string(line.empty() ? "" : "\n") + (image ? image + 1 : in.dli_fname) + at_ + " " + (in.dli_sname ? in.dli_sname : "?"); }
      Note([NSString stringWithFormat:@"STACK busy since %.0f ms\n%s", Wall() - beat, line.c_str()]);
    }
  }).detach();
  std::thread([] { for (;;) { const double from = Wall(); dispatch_semaphore_t seen = dispatch_semaphore_create(0); dispatch_async(dispatch_get_main_queue(), ^{ dispatch_semaphore_signal(seen); }); dispatch_semaphore_wait(seen, DISPATCH_TIME_FOREVER); if (Wall() - from > 60) Note([NSString stringWithFormat:@"MAIN THREAD busy for %.0f ms", Wall() - from]); usleep(4000); } }).detach();
}
static void Serve() {
  for (;;) @autoreleasepool {
    NSString* from = @((at + "-do").c_str());
    NSData* data = [NSData dataWithContentsOfFile:from];
    if (!data) { usleep(2000); continue; }
    [NSFileManager.defaultManager removeItemAtPath:from error:nil];
    NSDictionary* what = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if ([what[@"act"] isEqual:@"drag"]) Drag(what);
    if ([what[@"act"] isEqual:@"notes"]) { std::lock_guard<std::mutex> hold(notes); [[NSJSONSerialization dataWithJSONObject:@{@"id" : what[@"id"], @"notes" : noted ?: @[]} options:0 error:nil] writeToFile:@((at + "-did").c_str()) atomically:YES]; continue; }
    if ([what[@"act"] isEqual:@"js"]) {
      dispatch_semaphore_t done = dispatch_semaphore_create(0);
      __block NSString* said = nil;
      dispatch_async(dispatch_get_main_queue(), ^{ [(WKWebView*)Shown() evaluateJavaScript:what[@"code"] inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:^(id value, NSError* error) { said = error ? [@"ERROR " stringByAppendingString:error.userInfo[@"WKJavaScriptExceptionMessage"] ?: error.localizedDescription] : [value description]; dispatch_semaphore_signal(done); }]; });
      dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC));
      [[NSJSONSerialization dataWithJSONObject:@{@"id" : what[@"id"], @"said" : said ?: @"nothing"} options:0 error:nil] writeToFile:@((at + "-did").c_str()) atomically:YES];
      continue;
    }
    if ([what[@"act"] isEqual:@"shot"]) {
      __block NSData* png = nil;
      dispatch_semaphore_t done = dispatch_semaphore_create(0);
      dispatch_async(dispatch_get_main_queue(), ^{ [(WKWebView*)Shown() takeSnapshotWithConfiguration:nil completionHandler:^(NSImage* image, NSError*) { png = [[NSBitmapImageRep imageRepWithData:image.TIFFRepresentation] representationUsingType:NSBitmapImageFileTypePNG properties:@{}]; dispatch_semaphore_signal(done); }]; });
      dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC));
      [png writeToFile:what[@"path"] atomically:YES];
    }
    if ([what[@"act"] isEqual:@"move"] && getenv("F6_LOCKED")) { Post(NSEventTypeMouseMoved, [what[@"x"] doubleValue], [what[@"y"] doubleValue], [what[@"x"] doubleValue] - 2); usleep(30000); }
    else if ([what[@"act"] isEqual:@"move"]) { Mouse(kCGEventMouseMoved, ToScreen([what[@"x"] doubleValue], [what[@"y"] doubleValue])); usleep(30000); }
    __block NSMutableDictionary* out;
    dispatch_sync(dispatch_get_main_queue(), ^{
      if ([what[@"act"] isEqual:@"zero"]) calls.clear();
      if ([what[@"act"] isEqual:@"front"]) { [NSApp activateIgnoringOtherApps:YES]; [Shown().window makeKeyAndOrderFront:nil]; }
      out = Read();
    });
    out[@"id"] = what[@"id"];
    [[NSJSONSerialization dataWithJSONObject:out options:0 error:nil] writeToFile:@((at + "-did").c_str()) atomically:YES];
  }
}
static void Always(Class in, SEL name) { Method method = class_getInstanceMethod(in, name); IMP yes = imp_implementationWithBlock(^BOOL(id) { return YES; }); if (!class_addMethod(in, name, yes, method_getTypeEncoding(method))) method_setImplementation(class_getInstanceMethod(in, name), yes); }
static void Begin() {
  const char* path = getenv("F6_SLIDE");
  if (!path) return;
  if (getenv("F6_LOCKED")) { Method pressed = class_getClassMethod(NSEvent.class, @selector(pressedMouseButtons)); method_setImplementation(pressed, imp_implementationWithBlock(^NSUInteger(id) { return held; })); Always(NSWindow.class, @selector(isKeyWindow)); Always(NSWindow.class, @selector(isMainWindow)); Always(NSApplication.class, @selector(isActive)); Always(WKWebView.class, @selector(acceptsFirstMouse:)); }
  at = path;
  for (SEL name : {@selector(mouseDown:), @selector(mouseDragged:), @selector(mouseUp:), @selector(mouseMoved:)}) Count(WKWebView.class, name);
  if (getenv("F6_TIMELINE")) Timeline();
  std::thread(Serve).detach();
}
#ifdef BARE
int main() {
  @autoreleasepool {
    [NSApplication sharedApplication];
    NSApp.activationPolicy = NSApplicationActivationPolicyRegular;
    NSWindow* window = [[NSWindow alloc] initWithContentRect:NSMakeRect(60, 60, 900, 640) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];
    WKWebView* web = [[WKWebView alloc] initWithFrame:window.contentView.bounds];
    web.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    web.configuration.preferences.elementFullscreenEnabled = YES;
    if (getenv("F6_AGENT")) web.customUserAgent = @(getenv("F6_AGENT"));
    [window.contentView addSubview:web];
    [web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@(getenv("F6_URL"))]]];
    [window makeKeyAndOrderFront:nil];
    Begin();
    [NSApp run];
  }
}
#else
__attribute__((constructor)) static void Start() { unsetenv("DYLD_INSERT_LIBRARIES"); Begin(); }
#endif
