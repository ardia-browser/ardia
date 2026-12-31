#pragma once
#include "base/functional/callback.h"
namespace extensions {
class ExtensionInstallPromptClient {
 public:
  enum class Result { ACCEPTED, USER_CANCELED, ABORTED };
  struct DoneCallbackPayload {
    explicit DoneCallbackPayload(Result r) : result(r) {}
    Result result;
  };
  using DoneCallback = base::OnceCallback<void(DoneCallbackPayload)>;
};
}
