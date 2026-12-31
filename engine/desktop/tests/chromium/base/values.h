#pragma once
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

namespace base {

class DictValue;
class ListValue;
using BlobStorage = std::vector<uint8_t>;

class Value {
 public:
  enum class Type { NONE, BOOLEAN, INTEGER, DOUBLE, STRING, BINARY, DICT, LIST };

  Value() = default;
  explicit Value(bool value) : data_(value) {}
  explicit Value(int value) : data_(value) {}
  explicit Value(double value) : data_(value) {}
  explicit Value(std::string_view value) : data_(std::string(value)) {}
  explicit Value(const char* value) : data_(std::string(value)) {}
  explicit Value(std::string&& value) : data_(std::move(value)) {}
  explicit Value(BlobStorage value) : data_(std::move(value)) {}
  explicit Value(DictValue&& value);
  explicit Value(ListValue&& value);
  template <typename T>
  explicit Value(const T*) = delete;
  Value(Value&&) noexcept = default;
  Value& operator=(Value&&) noexcept = default;

  Type type() const { return static_cast<Type>(data_.index()); }
  bool is_none() const { return type() == Type::NONE; }
  bool is_bool() const { return type() == Type::BOOLEAN; }
  bool is_int() const { return type() == Type::INTEGER; }
  bool is_double() const { return type() == Type::DOUBLE; }
  bool is_string() const { return type() == Type::STRING; }
  bool is_blob() const { return type() == Type::BINARY; }
  bool is_dict() const { return type() == Type::DICT; }
  bool is_list() const { return type() == Type::LIST; }

  bool GetBool() const { return std::get<bool>(data_); }
  int GetInt() const { return std::get<int>(data_); }
  double GetDouble() const { return is_int() ? GetInt() : std::get<double>(data_); }
  std::string& GetString() { return std::get<std::string>(data_); }
  const std::string& GetString() const { return std::get<std::string>(data_); }
  const BlobStorage& GetBlob() const { return std::get<BlobStorage>(data_); }
  DictValue& GetDict() { return *std::get<std::shared_ptr<DictValue>>(data_); }
  const DictValue& GetDict() const { return *std::get<std::shared_ptr<DictValue>>(data_); }
  ListValue& GetList() { return *std::get<std::shared_ptr<ListValue>>(data_); }
  const ListValue& GetList() const { return *std::get<std::shared_ptr<ListValue>>(data_); }

  std::string* GetIfString() { return std::get_if<std::string>(&data_); }
  const std::string* GetIfString() const { return std::get_if<std::string>(&data_); }
  DictValue* GetIfDict() { return is_dict() ? &GetDict() : nullptr; }
  const DictValue* GetIfDict() const { return is_dict() ? &GetDict() : nullptr; }
  ListValue* GetIfList() { return is_list() ? &GetList() : nullptr; }
  const ListValue* GetIfList() const { return is_list() ? &GetList() : nullptr; }
  std::optional<bool> GetIfBool() const { return is_bool() ? std::optional(GetBool()) : std::nullopt; }
  std::optional<int> GetIfInt() const { return is_int() ? std::optional(GetInt()) : std::nullopt; }
  std::optional<double> GetIfDouble() const { return is_int() || is_double() ? std::optional(GetDouble()) : std::nullopt; }

  DictValue TakeDict() &&;
  Value Clone() const;
  friend bool operator==(const Value& a, const Value& b);

 private:
  std::variant<std::monostate, bool, int, double, std::string, BlobStorage, std::shared_ptr<DictValue>,
               std::shared_ptr<ListValue>>
      data_;
};

template <typename T>
concept ConvertsToValue = !std::same_as<std::remove_cvref_t<T>, Value> && std::constructible_from<Value, T>;

class DictValue {
  using Entries = std::map<std::string, Value, std::less<>>;

  template <typename Inner, typename Held>
  class Iterator {
   public:
    explicit Iterator(Inner inner) : inner_(inner) {}
    std::pair<const std::string&, Held&> operator*() const { return {inner_->first, inner_->second}; }
    Iterator& operator++() {
      ++inner_;
      return *this;
    }
    bool operator==(const Iterator&) const = default;

   private:
    Inner inner_;
  };

 public:
  using iterator = Iterator<Entries::iterator, Value>;
  using const_iterator = Iterator<Entries::const_iterator, const Value>;

  DictValue() = default;
  DictValue(DictValue&&) noexcept = default;
  DictValue& operator=(DictValue&&) noexcept = default;

  iterator begin() { return iterator(entries_.begin()); }
  iterator end() { return iterator(entries_.end()); }
  const_iterator begin() const { return const_iterator(entries_.begin()); }
  const_iterator end() const { return const_iterator(entries_.end()); }
  size_t size() const { return entries_.size(); }
  bool empty() const { return entries_.empty(); }
  bool contains(std::string_view key) const { return entries_.contains(key); }
  size_t EstimateMemoryUsage() const { return size() * 64; }

  Value* Set(std::string_view key, Value&& value) & {
    return &entries_.insert_or_assign(std::string(key), std::move(value)).first->second;
  }
  template <ConvertsToValue T>
  Value* Set(std::string_view key, T&& value) & {
    return Set(key, Value(std::forward<T>(value)));
  }
  template <typename T>
  DictValue&& Set(std::string_view key, T&& value) && {
    Set(key, std::forward<T>(value));
    return std::move(*this);
  }

  Value* Find(std::string_view key) {
    auto found = entries_.find(key);
    return found == entries_.end() ? nullptr : &found->second;
  }
  const Value* Find(std::string_view key) const { return const_cast<DictValue*>(this)->Find(key); }
  std::string* FindString(std::string_view key) {
    Value* value = Find(key);
    return value ? value->GetIfString() : nullptr;
  }
  const std::string* FindString(std::string_view key) const { return const_cast<DictValue*>(this)->FindString(key); }
  DictValue* FindDict(std::string_view key) {
    Value* value = Find(key);
    return value ? value->GetIfDict() : nullptr;
  }
  const DictValue* FindDict(std::string_view key) const { return const_cast<DictValue*>(this)->FindDict(key); }
  ListValue* FindList(std::string_view key) {
    Value* value = Find(key);
    return value ? value->GetIfList() : nullptr;
  }
  const ListValue* FindList(std::string_view key) const { return const_cast<DictValue*>(this)->FindList(key); }
  std::optional<bool> FindBool(std::string_view key) const {
    const Value* value = Find(key);
    return value ? value->GetIfBool() : std::nullopt;
  }
  std::optional<int> FindInt(std::string_view key) const {
    const Value* value = Find(key);
    return value ? value->GetIfInt() : std::nullopt;
  }
  std::optional<double> FindDouble(std::string_view key) const {
    const Value* value = Find(key);
    return value ? value->GetIfDouble() : std::nullopt;
  }

  bool Remove(std::string_view key) { return entries_.erase(std::string(key)) != 0; }
  void Merge(DictValue other) {
    for (auto& [key, value] : other.entries_) Set(key, std::move(value));
  }
  DictValue Clone() const {
    DictValue copy;
    for (const auto& [key, value] : entries_) copy.Set(key, value.Clone());
    return copy;
  }
  friend bool operator==(const DictValue&, const DictValue&) = default;

 private:
  Entries entries_;
};

class ListValue {
 public:
  ListValue() = default;
  ListValue(ListValue&&) noexcept = default;
  ListValue& operator=(ListValue&&) noexcept = default;

  auto begin() { return items_.begin(); }
  auto end() { return items_.end(); }
  auto begin() const { return items_.begin(); }
  auto end() const { return items_.end(); }
  size_t size() const { return items_.size(); }
  bool empty() const { return items_.empty(); }
  void clear() { items_.clear(); }
  Value& front() { return items_.front(); }
  const Value& front() const { return items_.front(); }
  Value& operator[](size_t index) { return items_[index]; }
  const Value& operator[](size_t index) const { return items_[index]; }
  bool contains(std::string_view text) const {
    for (const Value& item : items_) {
      if (item.is_string() && item.GetString() == text) return true;
    }
    return false;
  }

  void Append(Value&& value) & { items_.push_back(std::move(value)); }
  template <ConvertsToValue T>
  void Append(T&& value) & {
    Append(Value(std::forward<T>(value)));
  }
  template <typename T>
  ListValue&& Append(T&& value) && {
    Append(std::forward<T>(value));
    return std::move(*this);
  }
  template <typename Predicate>
  size_t EraseIf(Predicate predicate) {
    return std::erase_if(items_, predicate);
  }
  ListValue Clone() const {
    ListValue copy;
    for (const Value& item : items_) copy.Append(item.Clone());
    return copy;
  }
  friend bool operator==(const ListValue&, const ListValue&) = default;

 private:
  std::vector<Value> items_;
};

inline Value::Value(DictValue&& value) : data_(std::make_shared<DictValue>(std::move(value))) {}
inline Value::Value(ListValue&& value) : data_(std::make_shared<ListValue>(std::move(value))) {}
inline DictValue Value::TakeDict() && { return std::move(GetDict()); }
inline Value Value::Clone() const {
  if (is_dict()) return Value(GetDict().Clone());
  if (is_list()) return Value(GetList().Clone());
  Value copy;
  copy.data_ = data_;
  return copy;
}
inline bool operator==(const Value& a, const Value& b) {
  if (a.is_dict() && b.is_dict()) return a.GetDict() == b.GetDict();
  if (a.is_list() && b.is_list()) return a.GetList() == b.GetList();
  return a.data_ == b.data_;
}

class ValueView {
 public:
  ValueView(const Value& value) : value_(&value) {}
  ValueView(const DictValue& value) : value_(&value) {}
  ValueView(const ListValue& value) : value_(&value) {}
  template <typename Visitor>
  auto Visit(Visitor visitor) const {
    return std::visit([&](const auto* value) { return visitor(*value); }, value_);
  }
  Value Clone() const {
    return Visit([](const auto& value) { return Value(value.Clone()); });
  }

 private:
  std::variant<const Value*, const DictValue*, const ListValue*> value_;
};

}
