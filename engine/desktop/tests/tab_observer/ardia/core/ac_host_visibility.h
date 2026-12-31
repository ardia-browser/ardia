#pragma once
#include <optional>
namespace content { class WebContents; }
namespace ardiacore {
inline std::optional<bool> ShownByHost(content::WebContents*) { return std::nullopt; }
}
