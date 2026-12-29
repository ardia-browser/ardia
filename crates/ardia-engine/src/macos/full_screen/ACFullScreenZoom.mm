#import "ACFullScreenZoom.h"
#import "ACFullScreenZoomMath.h"

#import <ArdiaCore.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>

using namespace ardia_full_screen_zoom;

static constexpr NSTimeInterval kPictureTimeout = 0.15;
static constexpr NSTimeInterval kPlaceTimeout = 0.25;
static constexpr NSTimeInterval kPlaceKeeps = 0.3;
static constexpr NSTimeInterval kPaintTimeout = 0.35;
static constexpr NSTimeInterval kZoomDuration = 0.25;
static constexpr NSTimeInterval kBackdropDuration = 0.1;
static constexpr NSTimeInterval kShrinkDuration = 0.45;
static constexpr NSTimeInterval kUncoverDuration = 0.2;
static constexpr NSTimeInterval kLongestZoom = 3;
static constexpr CGFloat kSeeThroughEnoughToKeepDrawing = 0.999;
static NSString *const kSayWhenPainted = @"const wait = () => requestAnimationFrame(() => Math.abs(innerWidth * devicePixelRatio - %f) > 2 ? wait() : "
                                         @"requestAnimationFrame(() => post('result', '1'))); wait()";
static const void *const kZoomKey = &kZoomKey;
static const void *const kWindowZoomKey = &kWindowZoomKey;

static Box From(NSRect rect) {
  return {NSMinX(rect), NSMinY(rect), NSWidth(rect), NSHeight(rect)};
}

static NSRect To(const Box &rect) {
  return NSMakeRect(rect.x, rect.y, rect.width, rect.height);
}

static void After(NSTimeInterval delay, dispatch_block_t block) {
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(delay * NSEC_PER_SEC)), dispatch_get_main_queue(), block);
}

static NSRect OnScreen(NSView *view) {
  return [view.window convertRectToScreen:[view convertRect:view.bounds toView:nil]];
}

static Box FullScreenArea(NSScreen *screen) {
  Box area = From(screen.frame);
  area.height -= screen.safeAreaInsets.top;
  return area;
}

static BOOL AllNumbers(NSArray *values) {
  for (id value in values)
    if (![value isKindOfClass:NSNumber.class]) return NO;
  return YES;
}

static CAMediaTimingFunction *ZoomCurve() {
  return [CAMediaTimingFunction functionWithControlPoints:0.3 :0.0 :0.1 :1.0];
}

@interface ACFullScreenZoom ()
- (NSArray<NSWindow *> *)windowsKeptFor:(BOOL)fullScreen;
- (void)moveWindow:(BOOL)fullScreen;
- (BOOL)leavesThroughPage;
@end

static ACFullScreenZoom *ZoomOf(NSWindow *window) {
  return objc_getAssociatedObject(window, kWindowZoomKey);
}

static NSArray<NSWindow *> *KeptForEntering(id, SEL, NSWindow *window) {
  return [ZoomOf(window) windowsKeptFor:YES];
}

static NSArray<NSWindow *> *KeptForLeaving(id, SEL, NSWindow *window) {
  return [ZoomOf(window) windowsKeptFor:NO];
}

static void AnimateEntering(id, SEL, NSWindow *window, NSTimeInterval) {
  [ZoomOf(window) moveWindow:YES];
}

static void AnimateLeaving(id, SEL, NSWindow *window, NSTimeInterval) {
  [ZoomOf(window) moveWindow:NO];
}

static void Toggle(id window, SEL selector, id sender) {
  if ([ZoomOf(window) leavesThroughPage]) return;
  using ToggleImp = void (*)(id, SEL, id);
  reinterpret_cast<ToggleImp>([NSWindow instanceMethodForSelector:selector])(window, selector, sender);
}

static void TakeToggle(NSWindow *window) {
  const SEL toggle = @selector(toggleFullScreen:);
  Class owner = object_getClass(window);
  if ([owner instanceMethodForSelector:toggle] == [NSWindow instanceMethodForSelector:toggle]) class_addMethod(owner, toggle, (IMP)Toggle, "v@:@");
}

static BOOL TakeTransitions(NSWindow *window) {
  static NSHashTable<Class> *taken = [NSHashTable weakObjectsHashTable];
  id<NSWindowDelegate> delegate = window.delegate;
  Class owner = object_getClass(delegate);
  if (!owner) return NO;
  if ([taken containsObject:owner]) return YES;
  const SEL keepEntering = @selector(customWindowsToEnterFullScreenForWindow:), keepLeaving = @selector(customWindowsToExitFullScreenForWindow:);
  const SEL entering = @selector(window:startCustomAnimationToEnterFullScreenWithDuration:);
  const SEL leaving = @selector(window:startCustomAnimationToExitFullScreenWithDuration:);
  for (SEL selector : {keepEntering, keepLeaving, entering, leaving})
    if ([owner instancesRespondToSelector:selector]) return NO;
  class_addMethod(owner, keepEntering, (IMP)KeptForEntering, "@@:@");
  class_addMethod(owner, keepLeaving, (IMP)KeptForLeaving, "@@:@");
  class_addMethod(owner, entering, (IMP)AnimateEntering, "v@:@d");
  class_addMethod(owner, leaving, (IMP)AnimateLeaving, "v@:@d");
  [taken addObject:owner];
  return YES;
}

@implementation ACFullScreenZoom {
  __weak ArdiaCoreTab *_tab;
  __weak NSWindow *_window;
  NSPanel *_panel;
  CALayer *_backdrop;
  CALayer *_still;
  CALayer *_zooming;
  dispatch_block_t _report;
  id _transition;
  Box _element;
  NSDictionary *_place;
  NSTimeInterval _placedAt;
  NSRect _windowFrame;
  CGFloat _pageWidth;
  NSRect _pictured;
  NSUInteger _turn;
  BOOL _entered;
  BOOL _awaitsPlace;
  BOOL _askedPage;
  BOOL _askedPaint;
  BOOL _zoomed;
  BOOL _switched;
  BOOL _pageReady;
}

+ (instancetype)forTab:(ArdiaCoreTab *)tab make:(BOOL)make {
  ACFullScreenZoom *zoom = objc_getAssociatedObject(tab, kZoomKey);
  if (!zoom && make) {
    zoom = [ACFullScreenZoom new];
    zoom->_tab = tab;
    objc_setAssociatedObject(tab, kZoomKey, zoom, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
  return zoom;
}

+ (void)tab:(ArdiaCoreTab *)tab inWindow:(NSWindow *)window changes:(BOOL)fullScreen then:(dispatch_block_t)report {
  ACFullScreenZoom *zoom = [self forTab:tab make:fullScreen];
  const BOOL entered = zoom && zoom->_entered;
  [zoom drop];
  NSView *page = tab.view;
  const BOOL windowIsFull = (window.styleMask & NSWindowStyleMaskFullScreen) != 0;
  const BOOL shown = window.visible && window.onActiveSpace && window.alphaValue > 0.9 && window.level == NSNormalWindowLevel &&
                     (window.collectionBehavior & NSWindowCollectionBehaviorFullScreenPrimary) && page.window == window &&
                     !page.hiddenOrHasHiddenAncestor && NSApp.active;
  if (!zoom || !shown || !TakeTransitions(window) || windowIsFull == fullScreen ||
      (fullScreen ? NSHeight(window.frame) >= NSHeight(window.screen.frame) : !entered) ||
      NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion)
    return report();
  TakeToggle(window);
  zoom->_window = window;
  if (fullScreen) zoom->_windowFrame = window.frame;
  objc_setAssociatedObject(window, kWindowZoomKey, zoom, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  id<NSWindowDelegate> delegate = window.delegate;
  window.delegate = nil;
  window.delegate = delegate;
  zoom->_report = [report copy];
  if (fullScreen) [zoom enter];
  else [zoom leave];
}

+ (void)tab:(ArdiaCoreTab *)tab placed:(NSString *)json {
  NSData *data = [json dataUsingEncoding:NSUTF8StringEncoding];
  NSDictionary *place = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
  if (![place isKindOfClass:NSDictionary.class]) return;
  ACFullScreenZoom *zoom = [self forTab:tab make:YES];
  zoom->_place = place;
  zoom->_placedAt = CACurrentMediaTime();
  [zoom growIfReady];
}

+ (BOOL)hides:(ArdiaCoreTab *)tab {
  ACFullScreenZoom *zoom = [self forTab:tab make:NO];
  return zoom && zoom->_panel;
}

- (void)dealloc {
  [self stopWatching];
  [_panel close];
}

- (NSArray<NSWindow *> *)windowsKeptFor:(BOOL)fullScreen {
  NSWindow *window = _window;
  if (!_panel || !window || fullScreen != _entered) {
    if (!fullScreen) [self drop];
    return nil;
  }
  if (!fullScreen && !NSPointInRect(NSMakePoint(NSMidX(_windowFrame), NSMidY(_windowFrame)), window.screen.frame)) return nil;
  return @[ _panel, window ];
}

- (void)moveWindow:(BOOL)fullScreen {
  NSWindow *window = _window;
  if (fullScreen) window.styleMask |= NSWindowStyleMaskFullScreen;
  else window.styleMask &= ~NSWindowStyleMaskFullScreen;
  [window setFrame:fullScreen ? window.screen.frame : _windowFrame display:YES];
  if (_panel) [self askForPaint];
}

- (BOOL)leavesThroughPage {
  ArdiaCoreTab *tab = _tab;
  if (!_entered || _askedPage || !tab || !(_window.styleMask & NSWindowStyleMaskFullScreen)) return NO;
  _askedPage = YES;
  [tab exitFullscreen];
  return YES;
}

- (void)reportNow {
  dispatch_block_t report = _report;
  _report = nil;
  if (report) report();
}

- (void)stopWatching {
  if (_transition) [NSNotificationCenter.defaultCenter removeObserver:_transition];
  _transition = nil;
}

- (void)drop {
  ++_turn;
  [self stopWatching];
  [_panel close];
  _panel = nil;
  _backdrop = _still = _zooming = nil;
  _zoomed = _switched = _pageReady = _askedPaint = _entered = _awaitsPlace = _askedPage = NO;
  [self reportNow];
}

- (void)askForPaint {
  if (_askedPaint) return;
  _askedPaint = YES;
  const NSUInteger turn = _turn;
  __weak ACFullScreenZoom *weakSelf = self;
  NSScreen *screen = _window.screen;
  const CGFloat width = (_entered ? NSWidth(screen.frame) : _pageWidth) * screen.backingScaleFactor;
  [_tab evaluate:[NSString stringWithFormat:kSayWhenPainted, width] completion:^(NSString *) {
    ACFullScreenZoom *zoom = weakSelf;
    if (zoom && zoom->_turn == turn) [zoom pagePainted];
  }];
}

- (void)pagePainted {
  if (_pageReady) return;
  _pageReady = YES;
  if (!_entered) [self fadeBackdropTo:0 over:kUncoverDuration];
  [self liftIfDone];
}

- (void)windowSwitched {
  _switched = YES;
  [self askForPaint];
  [self liftIfDone];
  [self after:kPaintTimeout do:^(ACFullScreenZoom *zoom) {
    [zoom pagePainted];
  }];
}

- (void)zoomEnded {
  _zoomed = YES;
  [self liftIfDone];
}

- (void)liftIfDone {
  if (!_zoomed || !_pageReady) return;
  if (_switched) return [self lift];
  if (_entered) _panel.contentView.hidden = YES;
}

- (void)lift {
  NSPanel *panel = _panel;
  if (!panel) return;
  ++_turn;
  [self stopWatching];
  _panel = nil;
  _backdrop = _still = _zooming = nil;
  [self reportNow];
  [panel close];
}

- (void)after:(NSTimeInterval)delay do:(void (^)(ACFullScreenZoom *zoom))work {
  const NSUInteger turn = _turn;
  __weak ACFullScreenZoom *weakSelf = self;
  After(delay, ^{
    ACFullScreenZoom *zoom = weakSelf;
    if (zoom && zoom->_turn == turn) work(zoom);
  });
}

- (void)when:(NSNotificationName)name do:(void (^)(ACFullScreenZoom *zoom))work {
  __weak ACFullScreenZoom *weakSelf = self;
  _transition = [NSNotificationCenter.defaultCenter addObserverForName:name object:_window queue:nil usingBlock:^(NSNotification *) {
    ACFullScreenZoom *zoom = weakSelf;
    [zoom stopWatching];
    if (zoom) work(zoom);
  }];
}

- (void)showPicture:(CGImageRef)picture of:(NSRect)page part:(NSRect)part backdrop:(float)opacity {
  _pictured = page;
  NSScreen *screen = _window.screen ?: NSScreen.mainScreen;
  const NSRect stage = screen.frame;
  NSPanel *panel = [[NSPanel alloc] initWithContentRect:stage
                                              styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
  panel.releasedWhenClosed = NO;
  panel.opaque = NO;
  panel.backgroundColor = NSColor.clearColor;
  panel.hasShadow = NO;
  panel.ignoresMouseEvents = YES;
  panel.level = NSPopUpMenuWindowLevel;
  panel.animationBehavior = NSWindowAnimationBehaviorNone;
  panel.alphaValue = kSeeThroughEnoughToKeepDrawing;
  panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorStationary |
                             NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorIgnoresCycle;
  NSView *content = panel.contentView;
  content.wantsLayer = YES;
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  _still = [CALayer layer];
  _still.frame = NSOffsetRect(_pictured, -NSMinX(stage), -NSMinY(stage));
  _still.contents = opacity < 1 ? (__bridge id)picture : nil;
  _backdrop = [CALayer layer];
  _backdrop.frame = content.bounds;
  _backdrop.backgroundColor = NSColor.blackColor.CGColor;
  _backdrop.opacity = opacity;
  _zooming = [CALayer layer];
  _zooming.frame = NSOffsetRect(part, -NSMinX(stage), -NSMinY(stage));
  _zooming.contents = (__bridge id)picture;
  [self showPart:part];
  for (CALayer *layer in @[ _still, _backdrop, _zooming ]) {
    layer.contentsScale = screen.backingScaleFactor;
    [content.layer addSublayer:layer];
  }
  [CATransaction commit];
  _panel = panel;
  [panel orderFrontRegardless];
}

- (void)showPart:(NSRect)part {
  _zooming.contentsRect = To(UnitPart(From(part), From(_pictured)));
}

- (void)zoomTo:(NSRect)target over:(NSTimeInterval)duration {
  const NSRect stage = _panel.frame;
  [CATransaction begin];
  [CATransaction setAnimationDuration:duration];
  [CATransaction setAnimationTimingFunction:ZoomCurve()];
  _zooming.frame = NSOffsetRect(target, -NSMinX(stage), -NSMinY(stage));
  [CATransaction commit];
  [self after:duration do:^(ACFullScreenZoom *zoom) {
    [zoom zoomEnded];
  }];
}

- (void)fadeBackdropTo:(float)opacity over:(NSTimeInterval)duration {
  [CATransaction begin];
  [CATransaction setAnimationDuration:duration];
  _backdrop.opacity = opacity;
  [CATransaction commit];
}

- (void)enter {
  _entered = YES;
  const NSRect page = OnScreen(_tab.view);
  _pageWidth = NSWidth(page);
  _element = From(page);
  if (CACurrentMediaTime() - _placedAt > kPlaceKeeps) _place = nil;
  const NSUInteger turn = _turn;
  __weak ACFullScreenZoom *weakSelf = self;
  [_tab copyPicture:kPictureTimeout completion:^(CGImageRef picture) {
    ACFullScreenZoom *zoom = weakSelf;
    if (!zoom || zoom->_turn != turn) return;
    if (!picture) return [zoom drop];
    [zoom showPicture:picture of:page part:page backdrop:0];
    [CATransaction flush];
    zoom->_awaitsPlace = YES;
    [zoom growIfReady];
    [zoom after:kPlaceTimeout do:^(ACFullScreenZoom *late) {
      if (late->_awaitsPlace) [late growFrom:From(page)];
    }];
  }];
  [self after:kLongestZoom do:^(ACFullScreenZoom *zoom) {
    [zoom lift];
  }];
}

- (void)growIfReady {
  if (!_awaitsPlace || !_place) return;
  NSArray<NSNumber *> *place = _place[@"place"];
  NSNumber *width = _place[@"width"];
  Box element = From(_pictured);
  if ([place isKindOfClass:NSArray.class] && place.count == 4 && [width isKindOfClass:NSNumber.class] && AllNumbers(place))
    element = ElementInPage({place[0].doubleValue, place[1].doubleValue, place[2].doubleValue, place[3].doubleValue}, width.doubleValue, element);
  [self growFrom:element];
}

- (void)growFrom:(Box)element {
  _awaitsPlace = NO;
  _place = nil;
  _element = element;
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  const NSRect stage = _panel.frame;
  _zooming.frame = NSOffsetRect(To(element), -NSMinX(stage), -NSMinY(stage));
  [self showPart:To(element)];
  [CATransaction commit];
  [CATransaction flush];
  [self when:NSWindowDidEnterFullScreenNotification do:^(ACFullScreenZoom *zoom) {
    [zoom windowSwitched];
  }];
  [self zoomTo:To(Fitted(element.width, element.height, FullScreenArea(_window.screen))) over:kZoomDuration];
  [self fadeBackdropTo:1 over:kBackdropDuration];
  [self after:kBackdropDuration do:^(ACFullScreenZoom *zoom) {
    [zoom reportNow];
  }];
}

- (void)leave {
  ArdiaCoreTab *tab = _tab;
  const NSRect page = OnScreen(tab.view);
  const NSUInteger turn = _turn;
  __weak ACFullScreenZoom *weakSelf = self;
  [tab copyPicture:kPictureTimeout completion:^(CGImageRef picture) {
    ACFullScreenZoom *zoom = weakSelf;
    if (!zoom || zoom->_turn != turn) return;
    if (!picture) return [zoom drop];
    [zoom shrink:picture of:page];
  }];
  [self after:kLongestZoom do:^(ACFullScreenZoom *zoom) {
    [zoom lift];
  }];
}

- (void)shrink:(CGImageRef)picture of:(NSRect)page {
  [self showPicture:picture of:page part:To(Fitted(_element.width, _element.height, From(page))) backdrop:1];
  [CATransaction flush];
  [self zoomTo:To(_element) over:kShrinkDuration];
  [self when:NSWindowDidExitFullScreenNotification do:^(ACFullScreenZoom *zoom) {
    [zoom windowSwitched];
  }];
  [self reportNow];
}

@end
