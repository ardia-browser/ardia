#pragma once
#include "components/sessions/core/session_id.h"
#include "content/public/browser/web_contents.h"
namespace sessions {
struct SessionTabHelper {
  static SessionID IdForTab(content::WebContents* wc) { return SessionID(wc ? wc->tab_id_ : -1); }
};
}
