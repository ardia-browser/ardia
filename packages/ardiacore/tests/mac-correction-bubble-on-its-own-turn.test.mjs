import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const patch = readFileSync(new URL("../../../engine/patches/chromium-mac-correction-bubble-on-its-own-turn.patch", import.meta.url), "utf8");
const after = patch.slice(patch.indexOf("\n@@")).split("\n").filter((line) => /^[ +]/.test(line)).map((line) => line.slice(1)).join("\n");
const cut = (start, end) => {
  const from = after.indexOf(start);
  assert.notEqual(from, -1, start);
  const to = after.indexOf(end, from);
  assert.notEqual(to, -1, end);
  return after.slice(from, to);
};
const opens = cut("  RenderWidgetHostViewCocoa* __weak weakSelf", "\n}\n");
const guard = cut("  if (_pendingCorrectionResult != result) {", "  NSUInteger changeNumber");

const program = (opens, guard) => `
#import <AppKit/AppKit.h>
#include <cstdio>
#include <deque>
#include <functional>
static std::deque<std::function<void()>> tasks;
static CFRunLoopSourceRef source;
static bool inTask, bubble, queueRan;
static int during, shown, stale;
static void Post(std::function<void()> task) { tasks.push_back(std::move(task)); CFRunLoopSourceSignal(source); CFRunLoopWakeUp(CFRunLoopGetMain()); }
static void Work(void*) {
  if (inTask) return;
  while (!tasks.empty()) { auto task = std::move(tasks.front()); tasks.pop_front(); inTask = true; task(); inTask = false; }
}
static void Turn(double seconds) { CFRunLoopRunInMode(kCFRunLoopDefaultMode, seconds, false); }
@interface RenderWidgetHostViewCocoa : NSObject {
 @public
  NSObject* _pendingCorrectionResult;
}
@end
@implementation RenderWidgetHostViewCocoa
- (void)didGetRect:(NSObject*)result {
  const NSRect textRectInViewCoordinates = NSZeroRect;
${opens}
}
- (void)showCorrection:(NSObject*)result atRect:(NSRect)rect {
${guard}
  shown++;
  stale += _pendingCorrectionResult != result;
  bubble = true;
  Post([] { during += bubble; });
  dispatch_async(dispatch_get_main_queue(), ^{ queueRan = bubble; });
  Turn(0.2);
  bubble = false;
}
@end
int main() {
  @autoreleasepool {
    CFRunLoopSourceContext context = {};
    context.perform = Work;
    source = CFRunLoopSourceCreate(nullptr, 0, &context);
    CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
    RenderWidgetHostViewCocoa* view = [RenderWidgetHostViewCocoa new];
    NSObject *first = [NSObject new], *second = [NSObject new];
    view->_pendingCorrectionResult = first;
    Post([=] { [view didGetRect:first]; });
    Turn(0.4);
    const int once = shown, ran = during, queue = queueRan;
    view->_pendingCorrectionResult = first;
    Post([=] { [view didGetRect:first]; view->_pendingCorrectionResult = second; });
    Turn(0.4);
    __weak RenderWidgetHostViewCocoa* gone;
    @autoreleasepool { RenderWidgetHostViewCocoa* closed = [RenderWidgetHostViewCocoa new]; gone = closed; closed->_pendingCorrectionResult = first; [closed didGetRect:first]; }
    const bool freed = !gone;
    Turn(0.4);
    printf("%d %d %d %d %d %d", once, ran, queue, shown, stale, freed);
  }
}
`;

function run(opens, guard) {
  const scratch = mkdtempSync(join(tmpdir(), "ardia-bubble-"));
  const binary = join(scratch, "bubble");
  return new Promise((resolve, reject) => {
    const compile = execFile("clang++", ["-std=c++20", "-fobjc-arc", "-x", "objective-c++", "-", "-framework", "AppKit", "-o", binary], { timeout: 60_000 }, (error) => {
      if (error) return reject(error);
      execFile(binary, { encoding: "utf8", timeout: 60_000 }, (failed, output) => (failed ? reject(failed) : resolve(output.split(" ").map(Number))));
    });
    compile.stdin.end(program(opens, guard));
  }).finally(() => rmSync(scratch, { recursive: true, force: true }));
}

test("a page's tasks run while macOS waits in its text replacement bubble", { skip: process.platform !== "darwin" && "macOS only" }, async () => {
  const [now, inTheTask, onTheQueue, unchecked] = await Promise.all([
    run(opens, guard),
    run("  [self showCorrection:result atRect:textRectInViewCoordinates];", guard),
    run("  dispatch_async(dispatch_get_main_queue(), ^{ [self showCorrection:result atRect:textRectInViewCoordinates]; });", guard),
    run(opens, ""),
  ]);
  const [once, during, queueRan, shown, stale, freed] = now;
  assert.deepEqual({ once, during, queueRan }, { once: 1, during: 1, queueRan: 1 }, "the bubble opens once, and tasks and the main queue go on behind it");
  assert.deepEqual({ shown, stale, freed }, { shown: 1, stale: 0, freed: 1 }, "no bubble for a correction that is no longer pending or a page that is gone");
  assert.equal(inTheTask[1], 0, "from inside a task, the page waits");
  assert.equal(onTheQueue[2], 0, "from the main queue, the queue waits");
  assert.ok(unchecked[4] > 0, "without the check, an old correction shows");
});
