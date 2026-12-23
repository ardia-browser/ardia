#pragma once
#include "content/public/browser/browser_context.h"
namespace extensions {
class ExtensionPrefs {
 public:
  static ExtensionPrefs* Get(content::BrowserContext* context);
};
}
