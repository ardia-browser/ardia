#pragma once
#include <string>
#include "base/values.h"
#include "url/gurl.h"
namespace content { class WebContents; }
namespace ardia {
inline base::ListValue NavigationEntriesFor(content::WebContents*, bool) { return base::ListValue(); }
inline base::DictValue SecurityInfoFor(content::WebContents*) { return base::DictValue(); }
inline base::DictValue MediaStateFor(content::WebContents*) { return base::DictValue(); }
inline std::string OriginOf(const GURL&) { return {}; }
}
