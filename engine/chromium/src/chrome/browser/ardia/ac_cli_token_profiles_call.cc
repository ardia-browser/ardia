// Copyright 2026 Ardia. Apache-2.0.

#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/values.h"
#include "chrome/browser/ardia/ac_cli_token_policy.h"
#include "chrome/browser/ardia/ac_engine.h"

AC_ARGS_CALL(ac_cli_token_profiles) {
  ardia::Reply out = call.TakeReply();
  const base::Value* given = call.args().Find("profiles");
  std::optional<std::vector<std::string>> folders;
  if (given && given->is_list()) {
    folders.emplace();
    for (const base::Value& folder : given->GetList()) {
      if (!folder.is_string()) {
        return out.Error("bad profiles");
      }
      folders->push_back(folder.GetString());
    }
  } else if (given && !given->is_none()) {
    return out.Error("bad profiles");
  }
  const bool limited = folders.has_value();
  std::optional<int> closed = ardia::SetReachableProfiles(std::move(folders));
  if (!closed) {
    return out.Error("bad profiles");
  }
  base::DictValue reply;
  reply.Set("limited", limited);
  reply.Set("closed", *closed);
  out.Send(std::move(reply));
}
