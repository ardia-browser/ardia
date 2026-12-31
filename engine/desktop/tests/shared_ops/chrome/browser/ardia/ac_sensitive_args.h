#pragma once
#include <string>
namespace ardia { struct Secret { std::string v; const std::string& value() const { return v; } }; }
