#pragma once
class SessionID {
 public:
  explicit SessionID(int id = -1) : id_(id) {}
  int id() const { return id_; }
 private:
  int id_;
};
