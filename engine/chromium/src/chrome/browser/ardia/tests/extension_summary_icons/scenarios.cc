#include <cstdio>
#include <string>
#include <vector>

#include "chrome/browser/ardia/ac_extension_summary.h"

namespace {

constexpr float kActionIconSize = 16;

int failures = 0;

void Expect(const char* scenario,
            const std::vector<int>& sizes,
            const std::string& action_icon,
            const std::string& icon) {
  auto extension = std::make_shared<extensions::Extension>();
  extension->key = scenario;
  for (int size : sizes) {
    extension->action.set_icon.skia.reps.push_back({size / kActionIconSize, {size}});
  }
  Profile profile;
  profile.installed.push_back(extension);
  base::DictValue reply;
  ardia::ListExtensionSummary(&profile, ardia::Reply{&reply});
  const auto& row = (*reply.FindList("extensions"))[0].GetDict();
  const std::string& sent_action = *row.FindString("actionIcon");
  const std::string& sent_icon = *row.FindString("icon");
  if (sent_action != action_icon || sent_icon != icon) {
    ++failures;
    std::printf("%s: actionIcon \"%s\", icon \"%s\"\n", scenario, sent_action.c_str(), sent_icon.c_str());
  }
}

}

int main() {
  const std::string png = "data:image/png;base64,";
  Expect("sets 19 and 38 px", {19, 38}, png + "38", "");
  Expect("sets only 128 px", {128}, png + "128", "");
  Expect("sets 16 and 32 px", {16, 32}, png + "32", "");
  Expect("sets only 16 px", {16}, png + "16", "");
  Expect("sets no icon", {}, "", png + "40");
  gfx::PNGCodec::result = gfx::PNGCodec::Result::kFailure;
  Expect("encoding fails", {32}, "", png + "40");
  gfx::PNGCodec::result = gfx::PNGCodec::Result::kEmpty;
  Expect("encoding returns no bytes", {32}, "", png + "40");
  if (failures) return 1;
  std::puts("extension summary icons passed");
}
