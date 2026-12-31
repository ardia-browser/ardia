#pragma once
#include <optional>
#include <string>
#include <string_view>
#include "base/json/json_writer.h"
#include "base/values.h"
namespace ardia::desktop {
inline std::string SerializeJson(base::ValueView value) { return *base::WriteJson(value); }
inline base::DictValue OkDict() { base::DictValue d; d.Set("ok", true); return d; }
inline base::DictValue ErrorDict(std::string_view m) { base::DictValue d; d.Set("error", std::string(m)); return d; }
inline std::string StringArg(const base::DictValue& args, std::string_view key) {
  const std::string* v = args.FindString(key);
  return v ? *v : std::string();
}
inline std::optional<int> OptionalIntArg(const base::DictValue& args, std::string_view key) {
  return args.FindInt(key);
}
}
