#pragma once
#include <string>
namespace base {
class FilePath {
 public:
  using StringType = std::string;
  FilePath() = default;
  explicit FilePath(std::string value) : value_(std::move(value)) {}
  const std::string& value() const { return value_; }
  bool empty() const { return value_.empty(); }
  FilePath BaseName() const {
    auto pos = value_.find_last_of('/');
    return pos == std::string::npos ? *this : FilePath(value_.substr(pos + 1));
  }
  FilePath Append(const FilePath& other) const {
    return FilePath(value_.empty() ? other.value_ : value_ + "/" + other.value_);
  }
  bool operator==(const FilePath& other) const = default;
  bool operator<(const FilePath& other) const { return value_ < other.value_; }
 private:
  std::string value_;
};
}
