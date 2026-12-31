#pragma once
#include <optional>
#include <string>
#include <string_view>
#include "base/functional/callback.h"
#include "base/time/time.h"
#include "base/values.h"
namespace content { class WebContents; }
namespace ardia {
using DevToolsReply = base::OnceCallback<void(std::optional<base::DictValue>, std::optional<std::string>)>;
using DevToolsPreCall = base::RepeatingCallback<std::optional<std::string>(content::WebContents*, std::string_view)>;
inline void CallDevTools(content::WebContents*, const std::string&, base::DictValue, std::optional<base::TimeDelta>, DevToolsReply reply, DevToolsPreCall = {}) {
  std::move(reply).Run(base::DictValue(), std::nullopt);
}
}
