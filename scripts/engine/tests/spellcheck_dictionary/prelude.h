#ifndef ARDIA_SPELLCHECK_DICTIONARY_PRELUDE_H_
#define ARDIA_SPELLCHECK_DICTIONARY_PRELUDE_H_

#include <cstdlib>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <variant>

namespace base {

class Value {
 public:
  Value() = default;
  explicit Value(bool v) : data_(v) {}
  explicit Value(int v) : data_(v) {}
  explicit Value(std::string v) : data_(std::move(v)) {}

  std::optional<bool> GetIfBool() const {
    if (const bool* v = std::get_if<bool>(&data_)) {
      return *v;
    }
    return std::nullopt;
  }

  bool GetBool() const {
    if (const bool* v = std::get_if<bool>(&data_)) {
      return *v;
    }
    std::abort();
  }

  const std::string& GetString() const {
    if (const std::string* v = std::get_if<std::string>(&data_)) {
      return *v;
    }
    std::abort();
  }

 private:
  std::variant<std::monostate, bool, int, std::string> data_;
};

}

class GURL {
 public:
  GURL() = default;
  explicit GURL(std::string spec) : spec_(std::move(spec)) {}
  explicit GURL(std::string_view spec) : spec_(spec) {}
  explicit GURL(const char* spec) : spec_(spec) {}

  const std::string& spec() const { return spec_; }

  GURL Resolve(std::string_view relative) const {
    if (relative.empty()) {
      return *this;
    }
    if (relative.front() == '/') {
      const std::size_t scheme = spec_.find("://");
      if (scheme == std::string::npos) {
        return GURL(std::string(relative));
      }
      const std::size_t path = spec_.find('/', scheme + 3);
      const std::string origin =
          path == std::string::npos ? spec_ : spec_.substr(0, path);
      return GURL(origin + std::string(relative));
    }
    const std::size_t slash = spec_.rfind('/');
    const std::size_t scheme = spec_.find("://");
    if (slash == std::string::npos ||
        (scheme != std::string::npos && slash < scheme + 3)) {
      return GURL(spec_ + "/" + std::string(relative));
    }
    return GURL(spec_.substr(0, slash + 1) + std::string(relative));
  }

  bool operator==(const GURL& other) const = default;

 private:
  std::string spec_;
};

class PrefService {
 public:
  class Preference {
   public:
    explicit Preference(base::Value value) : value_(std::move(value)) {}
    const base::Value* GetValue() const { return &value_; }

   private:
    base::Value value_;
  };

  void SetBoolean(std::string path, bool value) {
    prefs_.insert_or_assign(std::move(path), Preference(base::Value(value)));
  }

  void SetInt(std::string path, int value) {
    prefs_.insert_or_assign(std::move(path), Preference(base::Value(value)));
  }

  void SetString(std::string path, std::string value) {
    prefs_.insert_or_assign(std::move(path),
                            Preference(base::Value(std::move(value))));
  }

  const Preference* FindPreference(std::string_view path) const {
    const auto it = prefs_.find(std::string(path));
    return it == prefs_.end() ? nullptr : &it->second;
  }

  bool GetBoolean(std::string_view path) const {
    const Preference* pref = FindPreference(path);
    return pref ? pref->GetValue()->GetBool() : false;
  }

  std::string GetString(std::string_view path) const {
    const Preference* pref = FindPreference(path);
    return pref ? pref->GetValue()->GetString() : std::string();
  }

 private:
  std::map<std::string, Preference> prefs_;
};

namespace prefs {
inline constexpr char kHeliumServicesEnabled[] = "helium.services.enabled";
inline constexpr char kHeliumServicesConsented[] = "helium.services.consented";
inline constexpr char kHeliumSpellcheckEnabled[] =
    "helium.services.spellcheck_files";
inline constexpr char kHeliumServicesOrigin[] = "helium.services.origin";
}

inline constexpr char kHeliumDefaultOrigin[] =
    "https://services-disabled.qjz9zk";
inline constexpr char kHeliumDummyOrigin[] =
    "https://services-disabled.qjz9zk";

inline GURL GetServicesBaseURL(const PrefService& prefs) {
  const std::string origin = prefs.GetString(prefs::kHeliumServicesOrigin);
  return origin.empty() ? GURL(kHeliumDefaultOrigin) : GURL(origin);
}

#endif
