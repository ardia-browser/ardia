#import "ArdiaPictureInPictureInternal.h"

#import <objc/runtime.h>

#include <cstdio>

static NSMutableArray<NSDictionary *> *gEmitted;
static NSMutableArray<NSString *> *gTabCalls;
static BOOL gAppActive;
static __weak NSWindow *gKeyWindow;
static __weak NSWindow *gMeetWindow;
static BOOL gMeetWindowUncovered;
static __weak NSWindow *gChromeWindow;
static NSHashTable<NSWindow *> *gShownWindows;

void ACPiPEmit(NSDictionary *event) { [gEmitted addObject:event]; }

uint64_t ACPiPTabIdent(ArdiaCoreTab *tab) { return tab ? 7 : 0; }

extern "C" bool ardia_bridge_background_guard_installed(void) { return false; }

@interface ACFakeTab : NSObject
@property(nonatomic, strong) NSView *view;
@end

@implementation ACFakeTab
- (NSString *)url {
  return @"https://meet.example/";
}
- (BOOL)audible {
  return YES;
}
- (void)noteShownByHost:(BOOL)shown {
  [gTabCalls addObject:shown ? @"shown" : @"hidden"];
}
- (void)exitPictureInPicture {
  [gTabCalls addObject:@"exit"];
}
@end

static int gFailures;

static void Expect(bool held, const char *what) {
  printf("%s %s\n", held ? "ok" : "FAILED", what);
  if (!held) gFailures++;
}

static void Swap(Class cls, SEL sel, id block) {
  Method method = class_getInstanceMethod(cls, sel);
  method_setImplementation(method, imp_implementationWithBlock(block));
}

static void FakeAppKitState() {
  Swap(NSApplication.class, @selector(isActive), ^BOOL(NSApplication *) {
    return gAppActive;
  });
  Swap(NSApplication.class, @selector(keyWindow), ^NSWindow *(NSApplication *) {
    return gAppActive ? gKeyWindow : nil;
  });
  Swap(NSWindow.class, @selector(isVisible), ^BOOL(NSWindow *window) {
    return [gShownWindows containsObject:window];
  });
  Swap(NSWindow.class, @selector(occlusionState), ^NSWindowOcclusionState(NSWindow *window) {
    if (window == gMeetWindow) return gMeetWindowUncovered ? NSWindowOcclusionStateVisible : 0;
    return [gShownWindows containsObject:window] ? NSWindowOcclusionStateVisible : 0;
  });
}

static BOOL ChromeFramelessWindow(id, SEL, NSWindow *window) { return window && window == gChromeWindow; }

static void FakeChromeClasses() {
  Class core = objc_allocateClassPair(NSObject.class, "ArdiaCoreWindow", 0);
  class_addMethod(object_getClass(core), @selector(isChromeFramelessWindow:), (IMP)ChromeFramelessWindow, "B@:@");
  objc_registerClassPair(core);
  objc_registerClassPair(objc_allocateClassPair(NSView.class, "RenderWidgetHostViewCocoa", 0));
  objc_registerClassPair(objc_allocateClassPair(NSWindow.class, "NativeWidgetMacFramelessNSWindow", 0));
}

static NSWindow *Window(Class cls, NSRect frame) {
  NSWindow *window = [[cls alloc] initWithContentRect:frame
                                            styleMask:NSWindowStyleMaskBorderless
                                              backing:NSBackingStoreBuffered
                                                defer:YES];
  window.releasedWhenClosed = NO;
  [gShownWindows addObject:window];
  return window;
}

static NSWindow *DocumentWindow() {
  NSWindow *window = Window(NSClassFromString(@"NativeWidgetMacFramelessNSWindow"), NSMakeRect(40, 40, 320, 180));
  window.level = NSFloatingWindowLevel;
  window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces;
  Class page = NSClassFromString(@"RenderWidgetHostViewCocoa");
  [window.contentView addSubview:[[page alloc] initWithFrame:window.contentView.bounds]];
  gChromeWindow = window;
  return window;
}

static void Reconsider(NSNotificationName name) { [NSNotificationCenter.defaultCenter postNotificationName:name object:NSApp]; }

static void UserIn(BOOL active, NSWindow *key, BOOL meetUncovered) {
  gAppActive = active;
  gKeyWindow = key;
  gMeetWindowUncovered = meetUncovered;
  Reconsider(active ? NSApplicationDidBecomeActiveNotification : NSApplicationDidResignActiveNotification);
  if (key) [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidBecomeKeyNotification object:key];
}

static NSArray<NSString *> *TakeCalls() {
  NSArray<NSString *> *calls = [gTabCalls copy];
  [gTabCalls removeAllObjects];
  return calls;
}

static BOOL Kept() {
  for (NSDictionary *event in gEmitted)
    if ([event[@"name"] isEqual:@"autoPictureInPictureKept"]) return YES;
  return NO;
}

static ArdiaCoreTab *MeetTabIn(NSWindow *window) {
  ACFakeTab *tab = [ACFakeTab new];
  tab.view = [[NSView alloc] initWithFrame:window.contentView.bounds];
  [window.contentView addSubview:tab.view];
  return (ArdiaCoreTab *)tab;
}

static void ClosedWhileAwayStaysClosedUntilBack(NSString *kind) {
  [gEmitted removeAllObjects];
  NSWindow *meet = Window(NSWindow.class, NSMakeRect(0, 0, 800, 600));
  NSWindow *other = Window(NSWindow.class, NSMakeRect(900, 0, 800, 600));
  gMeetWindow = meet;
  ArdiaCoreTab *tab = MeetTabIn(meet);
  const char *k = kind.UTF8String;
  char what[256];

  UserIn(YES, meet, YES);
  ardia_pip::NoteHostShown(tab, YES);
  TakeCalls();
  UserIn(NO, nil, NO);
  snprintf(what, sizeof what, "%s: leaving the app hides the Meet tab from Chrome, so automatic PiP opens", k);
  Expect([TakeCalls() isEqual:@[ @"hidden" ]], what);

  ardia_pip::TabChangedPictureInPicture(tab, @{@"active" : @YES, @"kind" : kind});
  ardia_pip::TabChangedPictureInPicture(tab, @{@"active" : @NO, @"kind" : kind, @"closedBy" : @"chrome", @"auto" : @YES});
  snprintf(what, sizeof what, "%s: closing the PiP with its close button while away holds the tab", k);
  Expect(Kept() && [ACPiPSource existingForTab:tab].heldUntilBack, what);

  UserIn(YES, other, YES);
  snprintf(what, sizeof what, "%s: a click in another Ardia window, with the Meet window in view, tells Chrome nothing", k);
  Expect(TakeCalls().count == 0, what);

  UserIn(NO, nil, NO);
  snprintf(what, sizeof what, "%s: a click in another app afterwards tells Chrome nothing, so the PiP stays closed", k);
  Expect(TakeCalls().count == 0, what);

  UserIn(YES, other, NO);
  UserIn(NO, nil, YES);
  UserIn(NO, nil, NO);
  snprintf(what, sizeof what, "%s: glimpses of the Meet window while in other apps tell Chrome nothing", k);
  Expect(TakeCalls().count == 0, what);

  UserIn(YES, meet, YES);
  snprintf(what, sizeof what, "%s: going back to the Meet window shows the tab to Chrome again", k);
  Expect([TakeCalls() isEqual:@[ @"shown" ]] && ![ACPiPSource existingForTab:tab].heldUntilBack, what);

  UserIn(NO, nil, NO);
  snprintf(what, sizeof what, "%s: leaving it again hides the tab, so automatic PiP can open again", k);
  Expect([TakeCalls() isEqual:@[ @"hidden" ]], what);

  ardia_pip::NoteHostShown(tab, NO);
  [gShownWindows removeObject:meet];
  [gShownWindows removeObject:other];
  TakeCalls();
}

static void PressingTheDocumentPipNeverClosesIt() {
  NSWindow *meet = Window(NSWindow.class, NSMakeRect(0, 0, 800, 600));
  gMeetWindow = meet;
  ArdiaCoreTab *tab = MeetTabIn(meet);
  NSWindow *pip = DocumentWindow();
  Expect(ardia_pip::IsPictureInPictureWindow(pip), "the stand-in reads as Chrome's document Picture in Picture window");

  UserIn(YES, meet, YES);
  ardia_pip::NoteHostShown(tab, YES);
  UserIn(NO, nil, NO);
  TakeCalls();
  ardia_pip::TabChangedPictureInPicture(tab, @{@"active" : @YES, @"kind" : @"document"});

  UserIn(YES, pip, YES);
  Expect(TakeCalls().count == 0,
         "a press on the document PiP that activates Ardia (its leave call button) neither closes the PiP nor shows the tab");
  Expect(!ardia_pip_user_in_another_app(), "other tabs (WebKit's) still count the person as in Ardia while they use the PiP");

  UserIn(NO, nil, NO);
  Expect(TakeCalls().count == 0, "the click lands in the PiP and Ardia going back behind tells Chrome nothing new");

  UserIn(YES, pip, YES);
  ardia_pip::NoteHostShown(tab, NO);
  TakeCalls();
  ardia_pip::NoteHostShown(tab, YES);
  Expect([TakeCalls() isEqual:@[ @"shown", @"exit" ]],
         "Ardia switching to the Meet tab while the PiP holds the key still shows it to Chrome and closes the PiP");
  ardia_pip::NoteHostShown(tab, NO);
  Expect([TakeCalls() isEqual:@[ @"hidden" ]], "Ardia switching away from it while the PiP holds the key still reaches Chrome");
  ardia_pip::TabChangedPictureInPicture(tab, @{@"active" : @NO, @"kind" : @"document", @"closedBy" : @"app"});
  ardia_pip::TabChangedPictureInPicture(tab, @{@"active" : @YES, @"kind" : @"document"});
  UserIn(NO, nil, NO);
  ardia_pip::NoteHostShown(tab, YES);
  TakeCalls();

  UserIn(YES, meet, YES);
  Expect([TakeCalls() isEqual:@[ @"shown", @"exit" ]], "going back to the Meet window still shows the tab and closes the PiP");

  ardia_pip::TabChangedPictureInPicture(tab, @{@"active" : @NO, @"kind" : @"document", @"closedBy" : @"app"});
  ardia_pip::NoteHostShown(tab, NO);
  [gShownWindows removeObject:meet];
  [gShownWindows removeObject:pip];
  TakeCalls();
}

int main() {
  @autoreleasepool {
    gEmitted = [NSMutableArray array];
    gTabCalls = [NSMutableArray array];
    gShownWindows = [NSHashTable weakObjectsHashTable];
    [NSApplication sharedApplication];
    FakeChromeClasses();
    FakeAppKitState();

    ClosedWhileAwayStaysClosedUntilBack(@"document");
    ClosedWhileAwayStaysClosedUntilBack(@"video");
    PressingTheDocumentPipNeverClosesIt();

    printf("%d failed\n", gFailures);
    return gFailures ? 1 : 0;
  }
}
