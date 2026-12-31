#pragma once
#include <string>
namespace net {
enum Error { OK = 0 };
inline std::string ErrorToShortString(Error) { return "OK"; }
}
