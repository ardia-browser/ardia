#pragma once
#include "third_party/blink/public/common/input/web_input_event.h"
namespace blink {
class WebKeyboardEvent : public WebInputEvent {
 public:
  int windows_key_code = 0;
};
}
