#pragma once

#import <AppKit/AppKit.h>

@class ArdiaCoreTab;

@interface ACFullScreenZoom : NSObject
+ (void)tab:(ArdiaCoreTab *)tab inWindow:(NSWindow *)window changes:(BOOL)fullScreen then:(dispatch_block_t)report;
+ (void)tab:(ArdiaCoreTab *)tab placed:(NSString *)json;
+ (BOOL)hides:(ArdiaCoreTab *)tab;
@end
