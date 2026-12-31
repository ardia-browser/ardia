#pragma once
namespace find_in_page {
struct FindNotificationDetails {
  int number_of_matches() const { return 0; }
  int active_match_ordinal() const { return 0; }
  bool final_update() const { return true; }
};
}
