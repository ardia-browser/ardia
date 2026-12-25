import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const patch = readFileSync(new URL("../../../engine/patches/chromium-mac-text-replacement-without-waiting.patch", import.meta.url), "utf8");
const added = patch.slice(patch.indexOf("\n--- a/")).split("\n").filter((line) => /^\+(?!\+\+ )/.test(line)).map((line) => line.slice(1)).join("\n");
const method = (start) => {
  const from = added.indexOf(start);
  assert.notEqual(from, -1, start);
  return added.slice(from, added.indexOf("\n}\n", from) + 3);
};
const change = {
  branch: added.match(/  if \(textCheckingTypes == NSTextCheckingTypeReplacement\) \{[^]+?\n  \}\n/)[0],
  methods: ["- (BOOL)textBeforeCursorMayBeReplaced {", "- (void)requestTextReplacement:", "- (void)didFindCorrection:"].map(method).join("\n"),
};

const program = (change) => `
#import <AppKit/AppKit.h>
#include <algorithm>
#include <cstdio>
#include <string>
#include <vector>
namespace base {
NSString* SysUTF16ToNSString(const std::u16string& s) { return [[NSString alloc] initWithCharacters:(const unichar*)s.data() length:s.size()]; }
std::u16string SysNSStringToUTF16(NSString* s) { std::u16string all(s.length, 0); [s getCharacters:(unichar*)all.data() range:NSMakeRange(0, s.length)]; return all; }
}
static std::vector<void (^)()> late;
static bool direct;
static const size_t window = 100;
static int waited, asked, entries = 1;
#define dispatch_async(queue, block) (block)()
@interface Result : NSObject
@property NSTextCheckingType resultType;
@property NSRange range;
@property(copy) NSString* replacementString;
@end
@implementation Result
- (Result*)resultByAdjustingRangesWithOffset:(NSInteger)by { Result* r = [Result new]; r.resultType = self.resultType; r.range = NSMakeRange(self.range.location + by, self.range.length); r.replacementString = self.replacementString; return r; }
@end
@interface Checker : NSObject
@property(readonly) NSDictionary* userReplacementsDictionary;
@end
@implementation Checker
- (NSDictionary*)userReplacementsDictionary {
  NSMutableDictionary* all = [@{@"om" : @"MO"} mutableCopy];
  for (int i = 1; i < entries; i++) all[[NSString stringWithFormat:@"entry %d", i]] = @"other";
  return all;
}
- (NSArray*)find:(NSString*)text {
  NSMutableArray* all = [NSMutableArray new];
  NSCharacterSet* letters = NSCharacterSet.letterCharacterSet;
  for (NSUInteger i = 0; i + 2 <= text.length; i++) {
    if (![[text substringWithRange:NSMakeRange(i, 2)] isEqual:@"om"]) continue;
    if (i && [letters characterIsMember:[text characterAtIndex:i - 1]]) continue;
    if (i + 2 < text.length && [letters characterIsMember:[text characterAtIndex:i + 2]]) continue;
    Result* r = [Result new]; r.resultType = NSTextCheckingTypeReplacement; r.range = NSMakeRange(i, 2); r.replacementString = @"MO"; [all addObject:r];
  }
  return all;
}
- (NSArray*)checkString:(NSString*)s range:(NSRange)a types:(NSTextCheckingType)b options:(id)c inSpellDocumentWithTag:(NSInteger)d orthography:(id)e wordCount:(id)f { waited++; return [self find:s]; }
- (void)requestCheckingOfString:(NSString*)s range:(NSRange)a types:(NSTextCheckingType)b options:(id)c inSpellDocumentWithTag:(NSInteger)d completionHandler:(void (^)(NSInteger, NSArray*, NSOrthography*, NSInteger))done { asked++; NSArray* found = [self find:s]; late.push_back(^{ done(0, found, nil, 0); }); }
@end
#define NSTextCheckingResult Result
struct Range { size_t at; size_t start() const { return at; } };
@interface RenderWidgetHostViewCocoa : NSObject {
 @public
  std::u16string _availableText, _pendingCorrectionText;
  size_t _availableTextOffset;
  Range _textSelectionRange;
  NSUInteger _availableTextChangeCounter, _pendingCorrectionChangeNumber, _textReplacementCancellations;
  Result* _pendingCorrectionResult;
  BOOL _hasMarkedText, _should;
  std::u16string document; size_t caret;
}
@property(readonly) Checker* spellChecker;
@property NSTextCheckingType allowedTextCheckingTypes, enabledTextCheckingTypes;
@end
@implementation RenderWidgetHostViewCocoa
- (Checker*)spellChecker { static Checker* one = [Checker new]; return one; }
- (void)insertText:(NSString*)text replacementRange:(NSRange)range { document.replace(range.location, range.length, base::SysNSStringToUTF16(text)); if (caret >= NSMaxRange(range)) caret += text.length - range.length; [self changed]; }
${change.methods}
- (void)requestTextSubstitutions {
  NSTextCheckingType textCheckingTypes = self.allowedTextCheckingTypes & self.enabledTextCheckingTypes;
  if (!textCheckingTypes) return;
  NSString* availableText = base::SysUTF16ToNSString(_availableText);
${change.branch}
  waited++;
}
- (void)offerCorrection:(NSTextCheckingResult*)result { [self offer:result]; }
- (BOOL)isPendingCorrectionTextUnchanged {
  const NSRange range = _pendingCorrectionResult.range;
  if (range.location < _availableTextOffset ||
      NSMaxRange(range) > _availableTextOffset + _availableText.length()) {
    return NO;
  }
  return _availableText.compare(range.location - _availableTextOffset,
                                range.length, _pendingCorrectionText) == 0;
}
- (void)didAcceptReplacementString:(NSString*)acceptedString
             forTextCheckingResult:(NSTextCheckingResult*)correction
                  withChangeNumber:(NSUInteger)changeNumber {

  if (acceptedString == nil)
    return;

  NSRange availableTextRange =
      NSMakeRange(_availableTextOffset, _availableText.length());

  if (NSMaxRange(correction.range) > NSMaxRange(availableTextRange))
    return;

  NSAttributedString* attString = [[NSAttributedString alloc]
      initWithString:base::SysUTF16ToNSString(_availableText)];
  NSRange trailingRange = NSMakeRange(
      NSMaxRange(correction.range),
      NSMaxRange(availableTextRange) - NSMaxRange(correction.range));

  if (trailingRange.length > 0 &&
      trailingRange.location < NSMaxRange(availableTextRange)) {
    NSRange trailingRangeInAvailableText = NSMakeRange(
        trailingRange.location - _availableTextOffset, trailingRange.length);
    NSString* trailingString =
        [attString.string substringWithRange:trailingRangeInAvailableText];


    if ([attString doubleClickAtIndex:trailingRangeInAvailableText.location]
            .location < trailingRangeInAvailableText.location)
      return;
  }

  [self insertText:acceptedString replacementRange:correction.range];
}
- (void)offer:(Result*)r { _pendingCorrectionResult = r; _pendingCorrectionChangeNumber = _availableTextChangeCounter; _pendingCorrectionText = _availableText.substr(r.range.location - _availableTextOffset, r.range.length); }
- (void)changed {
  const size_t from = caret > window ? caret - window : 0;
  _availableText = document.substr(from, caret - from + window); _availableTextOffset = from; _availableTextChangeCounter++; _textSelectionRange = {caret};
  Result* pending = _pendingCorrectionResult; const BOOL same = pending && [self isPendingCorrectionTextUnchanged];
  _pendingCorrectionResult = nil;
  if (same) { [self didAcceptReplacementString:pending.replacementString forTextCheckingResult:pending withChangeNumber:_pendingCorrectionChangeNumber]; return; }
  if (_should) { _should = NO; if (direct) { waited++; Result* found; for (Result* r in [self.spellChecker find:base::SysUTF16ToNSString(_availableText)]) if (NSMaxRange(r.range) + from == caret) found = [r resultByAdjustingRangesWithOffset:from]; if (found) [self offer:found]; } else { [self requestTextSubstitutions]; } }
}
@end
static std::u16string Play(const std::vector<int>& keys, const std::vector<int>& answers) {
  late.clear();
  RenderWidgetHostViewCocoa* view = [RenderWidgetHostViewCocoa new];
  view.allowedTextCheckingTypes = view.enabledTextCheckingTypes = NSTextCheckingTypeReplacement;
  size_t given = 0;
  for (size_t i = 0; i <= keys.size(); i++) {
    if (i < keys.size()) {
      const int key = keys[i];
      if (key < 4) { view->document.insert(view->caret, 1, u"om x"[key]); view->caret++; view->_should = YES; [view changed]; }
      else if (key == 6) { std::reverse(view->document.begin(), view->document.end()); view->_pendingCorrectionResult = nil; [view changed]; }
      else { view->_textReplacementCancellations++; view->_pendingCorrectionResult = nil; if (key == 4 && view->caret) view->document.erase(--view->caret, 1); if (key == 5 && view->caret) view->caret--; [view changed]; }
    }
    const size_t allow = i == keys.size() ? late.size() : std::min<size_t>(late.size(), i + 1 > (size_t)answers[i] ? given + 1 : given);
    for (; given < allow; given++) late[given]();
  }
  view->document.insert(view->caret, 1, u' '); view->caret++; [view changed];
  for (; given < late.size(); given++) late[given]();
  return view->document;
}
static std::u16string Typed(std::u16string text) {
  for (char16_t& one : text) one = one == u'M' ? u'o' : one == u'O' ? u'm' : one;
  return text;
}
int main() {
  const int length = 5, kinds = 7;
  long total = 1, runs = 0, same = 0, typedOnly = 0, changedWhileTyping = 0, wrongText = 0, replaced = 0;
  for (int i = 0; i < length; i++) total *= kinds;
  for (long code = 0; code < total; code++) @autoreleasepool {
    std::vector<int> keys;
    bool typing = true;
    for (long i = 0, c = code; i < length; i++, c /= kinds) {
      keys.push_back(c % kinds);
      typing &= c % kinds < 4;
    }
    direct = true;
    const auto today = Play(keys, std::vector<int>(length + 1, 0));
    direct = false;
    replaced += typing && today.find(u"MO") != std::u16string::npos;
    for (int delay = 0; delay <= length; delay++) {
      const auto now = Play(keys, std::vector<int>(length + 1, delay));
      runs++;
      typedOnly += typing;
      same += now == today;
      if (now == today) continue;
      changedWhileTyping += typing;
      wrongText += Typed(now) != Typed(today);
    }
  }
  int questions[2] = {};
  waited = 0;
  for (int longList : {0, 1}) {
    entries = longList ? 101 : 100;
    asked = 0;
    RenderWidgetHostViewCocoa* view = [RenderWidgetHostViewCocoa new];
    view.allowedTextCheckingTypes = view.enabledTextCheckingTypes = NSTextCheckingTypeReplacement;
    for (char16_t key : std::u16string(u"all these words stay as they are but om")) {
      view->document.push_back(key);
      view->caret++;
      view->_should = YES;
      [view changed];
    }
    questions[longList] = asked;
  }
  printf("%ld %ld %ld %ld %ld %d %d %d", runs, typedOnly, changedWhileTyping, wrongText, replaced, questions[0], questions[1], waited);
}
`;

function run(change) {
  const scratch = mkdtempSync(join(tmpdir(), "ardia-replacement-"));
  const binary = join(scratch, "typing");
  return new Promise((resolve, reject) => {
    const compile = execFile("clang++", ["-std=c++20", "-fobjc-arc", "-O2", "-x", "objective-c++", "-", "-framework", "AppKit", "-o", binary], { timeout: 60_000 }, (error) => {
      if (error) return reject(error);
      execFile(binary, { encoding: "utf8", timeout: 60_000 }, (failed, output) => (failed ? reject(failed) : resolve(output.split(" ").map(Number))));
    });
    compile.stdin.end(program(change));
  }).finally(() => rmSync(scratch, { recursive: true, force: true }));
}
const without = (from, to) => {
  assert.ok(change.methods.includes(from), from);
  return { ...change, methods: change.methods.replace(from, to) };
};

test("typing asks for a text replacement without waiting, and a late answer changes only the word it was for", { skip: process.platform !== "darwin" && "macOS only" }, async () => {
  const [now, everyKey, anyText, tooEarly] = await Promise.all([
    run(change),
    run({ ...change, branch: change.branch.replace("[self textBeforeCursorMayBeReplaced]", "YES") }),
    run({ ...change, methods: without("isTextUnchanged && cursor == end", "cursor == end").methods.replace("else if (isTextUnchanged)", "else") }),
    run(without("isTextUnchanged && cursor == end", "NO")),
  ]);
  const [runs, typedOnly, changedWhileTyping, wrongText, replaced, asked, askedWithLongList, waited] = now;
  assert.deepEqual({ runs, typedOnly }, { runs: 6 * 7 ** 5, typedOnly: 6 * 4 ** 5 });
  assert.ok(replaced > 0, "some of the sequences replace a word");
  assert.equal(changedWhileTyping, 0, "for somebody who only types, every delay gives the text a waiting check gives");
  assert.equal(wrongText, 0, "no other text changes, whatever the person or the page does meanwhile");
  assert.deepEqual({ asked, askedWithLongList, waited }, { asked: 1, askedWithLongList: 39, waited: 0 }, "39 characters, one of them ends an entry of the list; comparing more than 100 entries isn't worth it");
  assert.equal(everyKey[5], 39, "without the list check every character asks");
  assert.ok(anyText[3] > 0, "without comparing the text, a late answer replaces something else");
  assert.ok(tooEarly[2] > 0, "accepting right behind the word replaces the start of a longer one");
});
