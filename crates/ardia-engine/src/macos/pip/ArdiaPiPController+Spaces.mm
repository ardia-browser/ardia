#import "ArdiaPictureInPictureInternal.h"

@implementation ArdiaPiPController (Spaces)

- (void)activeSpaceChanged {
  ACPiPStamp *stamp = ACPiPStamp.begin;
  __weak ArdiaPiPController *weakSelf = self;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.6 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
    ArdiaPiPController *controller = weakSelf;
    NSWindow *window = controller.window;
    ACPiPSource *view = controller.view;
    if (!window || !window.isVisible || !window.hasShadow || window.isOnActiveSpace) return;
    if (view && !view.inPictureInPicture) return;
    const BOOL joins = ardia_pip::JoinsFullScreenSpaces(window);
    ardia_pip::NoteGesture(@"pip left behind on a Space switch window=%ld joins=%d", (long)window.windowNumber, joins);
    if (view) [view emit:@"autoPictureInPictureKept" payload:[stamp onto:@{@"reason" : joins ? @"leftOnSpaceSwitchJoining" : @"leftOnSpaceSwitch"}]];
    ardia_pip::RejoinFullScreenSpaces(window);
  });
}

@end
