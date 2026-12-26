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
const hunk = (pattern) => {
  const found = patch.split(/^@@.*$/m).slice(1).map((one) => one.split("\n").filter((line) => !line.startsWith("-")).map((line) => line.slice(1)).join("\n")).map((one) => one.match(pattern)).filter(Boolean);
  assert.equal(found.length, 1, String(pattern));
  return found[0][1];
};
const change = {
  branch: added.match(/  if \(textCheckingTypes == NSTextCheckingTypeReplacement\) \{[^]+?\n  \}\n/)[0],
  state: hunk(/(  struct LateReplacement \{[^]+?  BOOL _isTextSelectionGuessed;\n)/),
  methods: ["- (BOOL)textBeforeCursorMayBeReplaced {", "- (void)requestTextReplacement:", "- (void)didFindCorrection:", "- (void)applyLateReplacements {", "- (void)willSendReplacement:", "- (void)didReceiveText {", "- (void)cancelLateReplacements {"].map(method).join("\n"),
  sent: hunk(/_substitutionWasApplied = YES;\n([^]+?)  \[self insertText:acceptedString/),
  received: hunk(/  _textSelectionRange = range;\n([^]+?)  _substitutionWasApplied = NO;/),
  settled: hunk(/    \[self requestTextSubstitutions\];\n  \}\n([^]+?)  \[self requestTextSuggestions\];/),
  command: hunk(/(  if \(!isInsertCommand\) \{[^]+?\n  \}\n)  if \(_pendingCorrectionResult/),
  leaving: hunk(/  _pendingCorrectionResult = nil;\n([^]+?)\n  if \(!_hasMarkedText\)/),
  typed: hunk(/  if \(replacementRange\.location == NSNotFound\) \{\n([^]+?)    \/\/ Cancel selection/),
};

const program = (change) => `
#import <AppKit/AppKit.h>
#include <algorithm>
#include <cstdio>
#include <optional>
#include <set>
#include <string>
#include <tuple>
#include <utility>
#include <vector>
namespace base {
NSString* SysUTF16ToNSString(const std::u16string& s) { return [[NSString alloc] initWithCharacters:(const unichar*)s.data() length:s.size()]; }
std::u16string SysNSStringToUTF16(NSString* s) { std::u16string all(s.length, 0); [s getCharacters:(unichar*)all.data() range:NSMakeRange(0, s.length)]; return all; }
}
static std::vector<void (^)()> late;
static std::vector<size_t> askedAt;
static size_t now;
static NSString *word = @"om", *replacement = @"MO";
static bool echo, direct, leaves, answersFirst, never, together;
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
  NSMutableDictionary* all = [@{word : replacement} mutableCopy];
  for (int i = 1; i < entries; i++) all[[NSString stringWithFormat:@"entry %d", i]] = @"other";
  return all;
}
- (NSArray*)find:(NSString*)text {
  NSMutableArray* all = [NSMutableArray new];
  NSCharacterSet* letters = NSCharacterSet.letterCharacterSet;
  const NSUInteger size = word.length;
  for (NSUInteger i = 0; i + size <= text.length; i++) {
    if (![[text substringWithRange:NSMakeRange(i, size)] isEqual:word]) continue;
    if (i && [letters characterIsMember:[text characterAtIndex:i - 1]]) continue;
    if (i + size < text.length && [letters characterIsMember:[text characterAtIndex:i + size]]) continue;
    Result* r = [Result new]; r.resultType = NSTextCheckingTypeReplacement; r.range = NSMakeRange(i, size); r.replacementString = replacement; [all addObject:r];
  }
  return all;
}
- (NSArray*)checkString:(NSString*)s range:(NSRange)a types:(NSTextCheckingType)b options:(id)c inSpellDocumentWithTag:(NSInteger)d orthography:(id)e wordCount:(id)f { waited++; return [self find:s]; }
- (void)requestCheckingOfString:(NSString*)s range:(NSRange)a types:(NSTextCheckingType)b options:(id)c inSpellDocumentWithTag:(NSInteger)d completionHandler:(void (^)(NSInteger, NSArray*, NSOrthography*, NSInteger))done { asked++; askedAt.push_back(now); NSArray* found = [self find:s]; late.push_back(^{ done(0, found, nil, 0); }); }
@end
#define NSTextCheckingResult Result
struct Range { size_t at; size_t start() const { return at; } };
struct Message { int key; NSRange range; std::u16string text; size_t at; };
@interface RenderWidgetHostViewCocoa : NSObject {
 @public
  std::u16string _availableText, _pendingCorrectionText;
  size_t _availableTextOffset;
  Range _textSelectionRange;
  NSUInteger _availableTextChangeCounter, _pendingCorrectionChangeNumber;
  Result* _pendingCorrectionResult;
  BOOL _hasMarkedText, _shouldRequestTextSubstitutions, _substitutionWasApplied;
${change.state}
  std::u16string document; size_t caret, slow;
  std::vector<Message> page;
}
@property(readonly) Checker* spellChecker;
@property NSTextCheckingType allowedTextCheckingTypes, enabledTextCheckingTypes;
- (void)send:(Message)message;
@end
@implementation RenderWidgetHostViewCocoa
- (Checker*)spellChecker { static Checker* one = [Checker new]; return one; }
- (void)insertText:(NSString*)text replacementRange:(NSRange)replacementRange {
  if (replacementRange.location != NSNotFound) [self send:{-1, replacementRange, base::SysNSStringToUTF16(text), now}];
  if (replacementRange.location == NSNotFound) {
${change.typed}
    _textSelectionRange = {0};
  }
}
- (void)doCommand:(bool)isInsertCommand {
${change.command}
  if (!isInsertCommand) _pendingCorrectionResult = nil;
}
- (void)cancelComposition {
  _pendingCorrectionResult = nil;
${change.leaving}
}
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

  _substitutionWasApplied = YES;
${change.sent}
  [self insertText:acceptedString replacementRange:correction.range];
}
- (void)offer:(Result*)r { _pendingCorrectionResult = r; _pendingCorrectionChangeNumber = _availableTextChangeCounter; _pendingCorrectionText = _availableText.substr(r.range.location - _availableTextOffset, r.range.length); }
- (void)find {
  if (never) return;
  if (!direct) { [self requestTextSubstitutions]; return; }
  waited++;
  Result* found;
  for (Result* r in [self.spellChecker find:base::SysUTF16ToNSString(_availableText)]) if (NSMaxRange(r.range) + _availableTextOffset == caret) found = [r resultByAdjustingRangesWithOffset:_availableTextOffset];
  if (found) [self offer:found];
}
- (void)changed {
  const size_t from = caret > window ? caret - window : 0;
  _availableText = document.substr(from, caret - from + window); _availableTextOffset = from; _availableTextChangeCounter++;
  const Range range = {caret};
  _textSelectionRange = range;
${change.received}
  _substitutionWasApplied = NO;
  Result* pending = _pendingCorrectionResult; const BOOL same = pending && [self isPendingCorrectionTextUnchanged];
  _pendingCorrectionResult = nil;
  if (same) [self didAcceptReplacementString:pending.replacementString forTextCheckingResult:pending withChangeNumber:_pendingCorrectionChangeNumber];
  if (_shouldRequestTextSubstitutions && !_substitutionWasApplied) { _shouldRequestTextSubstitutions = NO; [self find]; }
${change.settled}
}
- (void)send:(Message)message { page.push_back(message); }
- (void)answer {
  while (!page.empty() && page.front().at + slow <= now) {
    const Message one = page.front();
    page.erase(page.begin());
    if (one.key == -1 && echo) [self changed];
    if (one.key == -1 && one.range.location > document.size()) {}
    else if (one.key == -1) { const size_t cut = std::min<size_t>(one.range.length, document.size() - one.range.location); document.replace(one.range.location, cut, one.text); if (caret >= one.range.location + cut) caret += one.text.size() - cut; }
    else if (one.key == 6) std::reverse(document.begin(), document.end());
    else if (one.key == 4) { if (caret) document.erase(--caret, 1); }
    else if (one.key == 5) { if (caret) caret--; }
    else document.insert(caret++, one.text);
    [self changed];
  }
}
- (void)press:(int)key {
  const std::u16string typed(1, u"om x"[key & 3]);
  if (key < 4) { _shouldRequestTextSubstitutions = YES; [self insertText:base::SysUTF16ToNSString(typed) replacementRange:NSMakeRange(NSNotFound, 0)]; }
  else if (key == 6) _pendingCorrectionResult = nil;
  else if (key == 5 && leaves) [self cancelComposition];
  else [self doCommand:false];
  [self send:{key, {}, typed, now}];
}
@end
static std::u16string Play(std::vector<int> keys, size_t answerDelay, size_t pageDelay) {
  late.clear();
  askedAt.clear();
  keys.push_back(2);
  RenderWidgetHostViewCocoa* view = [RenderWidgetHostViewCocoa new];
  view.allowedTextCheckingTypes = view.enabledTextCheckingTypes = NSTextCheckingTypeReplacement;
  view->slow = pageDelay;
  size_t given = 0;
  for (now = 0; now < keys.size() || given < late.size() || !view->page.empty(); now++) {
    if (now < keys.size()) [view press:keys[now]];
    for (bool more = true; more;) {
      const size_t before = given + view->_availableTextChangeCounter;
      if (answersFirst) for (; given < late.size() && (together ? 4 : askedAt[given]) + answerDelay <= now; given++) late[given]();
      [view answer];
      for (; given < late.size() && (together ? 4 : askedAt[given]) + answerDelay <= now; given++) late[given]();
      more = before != given + view->_availableTextChangeCounter;
    }
  }
  return view->document;
}
static std::u16string Typed(std::u16string text) {
  for (char16_t& one : text) one = one == u'M' ? u'o' : one == u'O' ? u'm' : one;
  return text;
}
int main() {
  const int length = 5, kinds = 7;
  long total = 1, runs = 0, changedWhileTyping = 0, wrongText = 0, replaced = 0, twice = 0, damaged = 0, lost = 0;
  for (int i = 0; i < length; i++) total *= kinds;
  for (NSArray<NSString*>* entry in @[ @[ @"om", @"MO" ], @[ @"om", @"HELLO" ], @[ @"om", @"O" ], @[ @"om", @"om om" ], @[ @"om", @"om x" ], @[ @"om", @"om" ], @[ @"o m", @"o" ], @[ @"o x", @"o x x" ] ]) for (long code = 0; code <= total; code++) @autoreleasepool {
    word = entry[0];
    NSString* const one = replacement = entry[1];
    const bool swapped = [one isEqual:@"MO"];
    std::vector<int> keys;
    bool typing = true, pageChanges = false;
    const bool threeWords = code == total;
    if (threeWords) for (unichar key : base::SysNSStringToUTF16([NSString stringWithFormat:@"%@ %@ %@", word, word, word])) keys.push_back(int(std::u16string(u"om x").find(key)));
    for (long i = 0, c = code; i < length && !threeWords; i++, c /= kinds) {
      keys.push_back(c % kinds);
      typing &= c % kinds < 4;
      pageChanges |= c % kinds == 6;
    }
    if (!typing && !swapped) continue;
    std::u16string typed;
    for (int key : keys) typed += u"om x   "[key];
    const std::u16string from = base::SysNSStringToUTF16(word), to = base::SysNSStringToUTF16(one);
    const size_t firstWord = typed.find(from);
    if (typing && !to.starts_with(from) && firstWord != std::u16string::npos && typed.replace(firstWord, from.size(), to).compare(firstWord, from.size(), from) == 0) continue;
    leaves = code % 2;
    std::vector<std::u16string> waiting;
    answersFirst = together = false;
    direct = true;
    for (int slow = 0; slow <= 3; slow++) waiting.push_back(Play(keys, 0, slow));
    never = true;
    const auto plain = Play(keys, 0, 0);
    never = false;
    direct = false;
    const auto& today = waiting[0];
    const size_t first = today.find(base::SysNSStringToUTF16(one));
    replaced += typing && first != std::u16string::npos;
    twice += typing && first != std::u16string::npos && today.find(base::SysNSStringToUTF16(one), first + 1) != std::u16string::npos;
    for (int wait = 0; wait <= (threeWords ? 12 : length); wait++) for (int slow = 0; slow <= (pageChanges ? 0 : 3); slow++) for (int order = 0; order < (pageChanges ? 1 : 3); order++) {
      answersFirst = order == 1;
      together = order == 2;
      const auto text = Play(keys, wait, slow);
      runs++;
      if (threeWords) {
        bool whole = false;
        for (int which = 0; which < 8; which++) whole |= text == (which & 1 ? to : from) + u" " + (which & 2 ? to : from) + u" " + (which & 4 ? to : from) + u" ";
        damaged += !whole;
        lost += slow == 0 && text != waiting[0];
        continue;
      }
      if (text == waiting[slow]) continue;
      changedWhileTyping += typing;
      wrongText += swapped && Typed(text) != plain && Typed(text) != Typed(waiting[slow]);
    }
  }
  leaves = false;
  long early = 0;
  struct Repeating { NSString *from, *to; const char16_t* typed; };
  for (const Repeating& one : {Repeating{@"o x", @"o", u"o x x x o x"}, Repeating{@"o x", @"o x x", u"o x x x o x"}, Repeating{@"x x", @"x", u"x x x x x x"}, Repeating{@"x", @"x x", u"x x x"}, Repeating{@"o x", @"o x", u"o x x o x"}, Repeating{@"o x x", @"o", u"o x x x x o x x"}}) {
    word = one.from;
    replacement = one.to;
    const std::u16string from = base::SysNSStringToUTF16(word), to = base::SysNSStringToUTF16(replacement), typed = std::u16string(one.typed) + u" ";
    std::vector<int> keys;
    for (char16_t key : std::u16string(one.typed)) keys.push_back(int(std::u16string(u"om x").find(key)));
    std::set<std::tuple<size_t, int, std::u16string>> reached;
    std::vector<std::tuple<size_t, int, std::u16string>> open = {{0, 0, u""}};
    std::set<std::u16string> possible;
    while (!open.empty()) {
      const auto state = open.back();
      open.pop_back();
      if (!reached.insert(state).second) continue;
      const auto& [at, times, text] = state;
      if (at == typed.size()) possible.insert(text);
      else open.push_back({at + 1, times, text + typed[at]});
      for (size_t found = text.find(from); times < 6 && found != std::u16string::npos; found = text.find(from, found + 1)) {
        const size_t end = found + from.size();
        if ((!found || text[found - 1] == u' ') && (end == text.size() || text[end] == u' ')) open.push_back({at, times + 1, text.substr(0, found) + to + text.substr(end)});
      }
    }
    for (int wait = 0; wait <= 12; wait++) for (int slow = 0; slow <= 6; slow++) for (int order = 0; order < 2; order++) for (bool repeats : {false, true}) {
      echo = repeats;
      answersFirst = order;
      together = false;
      const auto text = Play(keys, wait, slow);
      const bool whole = possible.contains(text);
      early += !whole;
    }
  }
  echo = false;
  word = @"om";
  replacement = @"MO";
  now = 0;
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
      view->_shouldRequestTextSubstitutions = YES;
      [view changed];
    }
    questions[longList] = asked;
  }
  printf("%ld %ld %ld %ld %ld %d %d %d %ld %ld %ld", runs, twice, changedWhileTyping, wrongText, replaced, questions[0], questions[1], waited, damaged, lost, early);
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
const without = (part, from, to = "") => {
  assert.ok(change[part].includes(from), from);
  return run({ ...change, [part]: change[part].replace(from, to) });
};

test("typing asks for a text replacement without waiting, and a late answer changes only the word it was for", { skip: process.platform !== "darwin" && "macOS only" }, async () => {
  const [now, everyKey, ...broken] = await Promise.all([
    run(change),
    without("branch", "[self textBeforeCursorMayBeReplaced]", "YES"),
    without("methods", "_availableText.compare(range.location - _availableTextOffset,\n                               range.length, late.text) != 0", "false"),
    without("methods", "!_sentReplacement && "),
    without("methods", "range.location += _replacementShifts[i].second;"),
    without("methods", "!_isTextSelectionGuessed &&"),
    without("command", "[self cancelLateReplacements];"),
    without("leaving", "[self cancelLateReplacements];"),
    without("typed", "_isTextSelectionGuessed = YES;"),
    without("methods", "isReplaced && isNotReplaced &&", "false &&"),
    without("methods", "showsLonger != (textWith.length() == longer)", "true"),
    without("settled", "[self applyLateReplacements];"),
  ]);
  const [runs, twice, changedWhileTyping, wrongText, replaced, asked, askedWithLongList, waited, damaged, lost, early] = now;
  assert.ok(replaced > 0 && twice > 0, "some of the sequences replace one word, some two");
  assert.ok(runs > 100_000, `${runs} runs`);
  assert.equal(changedWhileTyping, 0, "for somebody who only types, every delay of macOS and the page gives the text a waiting check gives");
  assert.deepEqual({ damaged, lost }, { damaged: 0, lost: 0 }, "with three words in a row, each is replaced whole or left alone, and all are replaced if the page keeps up");
  assert.equal(early, 0, "a page that reports its old text once more doesn't count as having replaced the word");
  assert.equal(wrongText, 0, "no other text changes, whatever the person or the page does meanwhile");
  assert.deepEqual({ asked, askedWithLongList, waited }, { asked: 1, askedWithLongList: 39, waited: 0 }, "39 characters, one of them ends an entry of the list; comparing more than 100 entries isn't worth it");
  assert.equal(everyKey[5], 39, "without the list check every character asks");
  assert.deepEqual(broken.map((one) => one[2] + one[3] + one[8] + one[9] + one[10] > 0), broken.map(() => true), "every part of the change is needed");
});
