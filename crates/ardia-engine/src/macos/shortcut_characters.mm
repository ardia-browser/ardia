#import "shortcut_characters.h"

#import <Carbon/Carbon.h>

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"

namespace {

constexpr UInt32 kNoModifiers = 0;
constexpr UInt32 kCommandLayer = 1;
constexpr UInt32 kShiftLayer = 2;
constexpr UniCharCount kLongestTranslation = 4;
constexpr UInt16 kFirstKey = 0;

class KeyboardLayout {
 public:
  KeyboardLayout() : source_(TISCopyCurrentKeyboardLayoutInputSource()) {
    if (!source_) return;
    CFDataRef data = static_cast<CFDataRef>(TISGetInputSourceProperty(source_, kTISPropertyUnicodeKeyLayoutData));
    if (data) layout_ = reinterpret_cast<const UCKeyboardLayout *>(CFDataGetBytePtr(data));
  }

  ~KeyboardLayout() {
    if (source_) CFRelease(source_);
  }

  KeyboardLayout(const KeyboardLayout &) = delete;
  KeyboardLayout &operator=(const KeyboardLayout &) = delete;

  bool usable() const { return layout_ != nullptr; }

  NSString *Translate(UInt16 keyCode, UInt32 modifierLayer) const {
    UInt32 deadKeyState = 0;
    UniCharCount length = 0;
    UniChar characters[kLongestTranslation] = {0};
    const OSStatus status = UCKeyTranslate(layout_, keyCode, kUCKeyActionDown, modifierLayer, LMGetKbdType(),
                                           kUCKeyTranslateNoDeadKeysMask, &deadKeyState, kLongestTranslation,
                                           &length, characters);
    if (status != noErr) return @"";
    return [NSString stringWithCharacters:characters length:length];
  }

 private:
  TISInputSourceRef source_;
  const UCKeyboardLayout *layout_ = nullptr;
};

bool IsAscii(NSString *text) {
  for (NSUInteger index = 0; index < text.length; ++index) {
    if ([text characterAtIndex:index] >= 0x80) return false;
  }
  return true;
}

bool IsPrintableAscii(NSString *text) {
  if (text.length != 1) return false;
  const unichar character = [text characterAtIndex:0];
  return character >= 0x20 && character < 0x7F;
}

bool LettersAreNotAsciiButShortcutsAre(const KeyboardLayout &layout) {
  return !IsAscii(layout.Translate(kFirstKey, kNoModifiers)) && IsAscii(layout.Translate(kFirstKey, kCommandLayer));
}

}

namespace ardia_shortcut {

NSString *Characters(NSEvent *event) {
  NSString *typed = event.charactersIgnoringModifiers ?: @"";
  const NSEventModifierFlags shortcutModifiers =
      NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagOption;
  if ((event.modifierFlags & shortcutModifiers) == 0) return typed;
  const KeyboardLayout layout;
  if (!layout.usable() || !LettersAreNotAsciiButShortcutsAre(layout)) return typed;
  const bool shifted = (event.modifierFlags & NSEventModifierFlagShift) != 0;
  NSString *translated = layout.Translate(event.keyCode, shifted ? (kCommandLayer | kShiftLayer) : kCommandLayer);
  return IsPrintableAscii(translated) ? translated : typed;
}

}

#pragma clang diagnostic pop
