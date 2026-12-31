#pragma once
#include <charconv>
#include <cstdint>
#include <cstdio>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include "base/values.h"

namespace base {

enum JsonOptions { OPTIONS_OMIT_DOUBLE_TYPE_PRESERVATION = 2 };

class JSONWriter {
 public:
  static bool Write(ValueView node, std::string* json) {
    json->clear();
    json->reserve(1024);
    node.Visit([json](const auto& value) { Build(value, json); });
    return true;
  }

 private:
  static void Escape(std::string_view text, std::string* json) {
    json->push_back('"');
    for (unsigned char c : text) {
      if (c == '"' || c == '\\') {
        json->push_back('\\');
        json->push_back(static_cast<char>(c));
      } else if (c < 32) {
        char escaped[8];
        std::snprintf(escaped, sizeof(escaped), "\\u%04X", c);
        json->append(escaped);
      } else {
        json->push_back(static_cast<char>(c));
      }
    }
    json->push_back('"');
  }

  static void Build(const DictValue& dict, std::string* json) {
    json->push_back('{');
    for (bool first = true; const auto& [key, child] : dict) {
      if (!std::exchange(first, false)) json->push_back(',');
      Escape(key, json);
      json->push_back(':');
      Build(child, json);
    }
    json->push_back('}');
  }

  static void Build(const ListValue& list, std::string* json) {
    json->push_back('[');
    for (bool first = true; const Value& child : list) {
      if (!std::exchange(first, false)) json->push_back(',');
      Build(child, json);
    }
    json->push_back(']');
  }

  static void Build(const Value& node, std::string* json) {
    if (node.is_none()) {
      json->append("null");
    } else if (node.is_bool()) {
      json->append(node.GetBool() ? "true" : "false");
    } else if (node.is_int()) {
      json->append(std::to_string(node.GetInt()));
    } else if (node.is_double()) {
      char text[32];
      json->append(text, std::to_chars(text, text + sizeof(text), node.GetDouble()).ptr);
    } else if (node.is_string()) {
      Escape(node.GetString(), json);
    } else if (node.is_dict()) {
      Build(node.GetDict(), json);
    } else if (node.is_list()) {
      Build(node.GetList(), json);
    }
  }
};

inline std::optional<std::string> WriteJson(ValueView value) {
  std::string json;
  JSONWriter::Write(value, &json);
  return json;
}
inline std::optional<std::string> WriteJsonWithOptions(ValueView value, uint32_t, size_t = 200) {
  return WriteJson(value);
}

}
