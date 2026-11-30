#ifndef ARDIA_LINUX_AC_LINUX_PAGE_OPERATIONS_H_
#define ARDIA_LINUX_AC_LINUX_PAGE_OPERATIONS_H_

#include <stddef.h>

#include <array>
#include <string_view>

namespace ardiacore {

enum class LinuxPageOperationArgs { kNone, kReplace, kLook, kPoint, kSelectors };

struct LinuxPageOperation {
  std::string_view name;
  size_t length;
  std::string_view sha256;
  LinuxPageOperationArgs args;
  std::string_view suffix;
};

inline constexpr std::array<std::string_view, 3> kLinuxReaderLookThemes = {{"light", "sepia", "dark"}};
inline constexpr int kLinuxReaderLookSizes = 5;
inline constexpr std::array<std::string_view, 2> kLinuxReaderLookFonts = {{"serif", "sans"}};
inline constexpr std::array<std::string_view, 3> kLinuxReaderLookWidths = {{"narrow", "medium", "wide"}};

inline constexpr std::array<LinuxPageOperation, 16> kLinuxPageOperations = {{
    {"selectionContext", 1008, "62ba51dd7be1cd91d50b0589d3ed77c5f255976d926e396238962989cfe5bab6", LinuxPageOperationArgs::kNone, ""},
    {"hasSelection", 69, "9bb48919244a58886c424cbc69298a078e3d3958c320cb696c7ac697facdb811", LinuxPageOperationArgs::kNone, ""},
    {"jumpToSelection", 1751, "bac34cf89afc24d8bb87418864914717a177d14adeb141e91fdd111b0ecba730", LinuxPageOperationArgs::kNone, ""},
    {"replaceInField", 3685, "47debcd4188e773db97bd81d575c0b524ef0c4d1b444eb012a6f50a074cb9b2c", LinuxPageOperationArgs::kReplace, ")"},
    {"selectedText", 81, "e981a1488b91874e78f575240afb0c8fa7431ef388b18bb0c2338d0b31c77252", LinuxPageOperationArgs::kNone, ""},
    {"readerCheck", 18065, "0f08fa8d40279c5a54c700234fff92a8eab935afbb882d5ec833acb573f186c9", LinuxPageOperationArgs::kNone, ""},
    {"readerState", 16803, "c58f9b0b64efea57b486d5d74a2b6cd0b83876ccd8e36c0a61fbbdc9cf5195fd", LinuxPageOperationArgs::kNone, ""},
    {"readerHide", 16802, "72b58818f67cad429cdf6bc47592ac29a50d71b8259e8c8383559311361aa541", LinuxPageOperationArgs::kNone, ""},
    {"readerToggle", 49549, "aca66115b0752a9176afb7a97ddf5eab6e006c204f6ae8a366b5440729f53b24", LinuxPageOperationArgs::kLook, ")));"},
    {"readerOpen", 49547, "7c44eeff241020730f8a57339a13d31e97ad157023be59c9ce54904b97ae26b5", LinuxPageOperationArgs::kLook, ")));"},
    {"readerSetLook", 16800, "51a35502aac7a571a80c255994e7fc0f143d7145b50bff4435287f559b1d05c6", LinuxPageOperationArgs::kLook, "])));"},
    {"elementPickerStart", 11671, "33829e4d5f85222208e734c9a767bba59aac7488860d00b99ee37c11cfb9be48", LinuxPageOperationArgs::kPoint, "])).then((v) => { window[Symbol.for(\"ardia.elementPicker\")].linuxPick = { value: v === undefined ? null : v }; }, () => { window[Symbol.for(\"ardia.elementPicker\")].linuxPick = { value: null }; });"},
    {"elementPickerTake", 324, "0f0eaa1b3b91b91af67550c35b0afcfe7d0310c9ef3a06855624985631327045", LinuxPageOperationArgs::kNone, ""},
    {"elementPickerCancel", 11753, "e13d35dad4acfc37802e6ac1fdb2547453cc7f80e5607026542d3788a5d984ce", LinuxPageOperationArgs::kNone, ""},
    {"elementPickerApply", 11671, "9796cc69325a00533bdc7dd50a588aaaa21c615ca4f6be04f6f4722703408589", LinuxPageOperationArgs::kSelectors, "])).then((v) => post(\"result\", JSON.stringify(v)), () => post(\"result\", \"null\"));"},
    {"elementPickerUnhide", 11672, "184e2774a14737606df07e951ed6444d36e2a5fc39747f902caceb61acc1a339", LinuxPageOperationArgs::kSelectors, "])).then((v) => post(\"result\", JSON.stringify(v)), () => post(\"result\", \"null\"));"},
}};

}

#endif
