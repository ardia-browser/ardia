#pragma once
#include <string>
namespace content {
class BrowserContext {
 public:
  std::string path;
  const BrowserContext& GetPath() const { return *this; }
  std::string AsUTF8Unsafe() const { return path; }
  bool off_the_record = false;
  bool IsOffTheRecord() const { return off_the_record; }
};
}
