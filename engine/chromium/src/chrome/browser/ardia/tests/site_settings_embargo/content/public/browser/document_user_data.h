#pragma once
#include <cstdint>
#include <map>
#include <memory>
#include "content/public/browser/render_frame_host.h"

namespace content {

template <typename T>
class DocumentUserData {
 public:
  explicit DocumentUserData(RenderFrameHost*) {}
  virtual ~DocumentUserData() = default;
  struct Entry {
    uint64_t document_id = 0;
    std::unique_ptr<T> data;
  };
  static std::map<RenderFrameHost*, Entry>& Store() {
    static std::map<RenderFrameHost*, Entry> map;
    return map;
  }
  static T* GetForCurrentDocument(RenderFrameHost* rfh) {
    auto it = Store().find(rfh);
    if (it == Store().end() || it->second.document_id != rfh->document_id) {
      return nullptr;
    }
    return it->second.data.get();
  }
  static T* GetOrCreateForCurrentDocument(RenderFrameHost* rfh) {
    auto& entry = Store()[rfh];
    if (!entry.data || entry.document_id != rfh->document_id) {
      entry.document_id = rfh->document_id;
      entry.data.reset(new T(rfh));
    }
    return entry.data.get();
  }
};

#define DOCUMENT_USER_DATA_KEY_DECL() [[maybe_unused]] static int kDocDataKey
#define DOCUMENT_USER_DATA_KEY_IMPL(Type) [[maybe_unused]] int Type::kDocDataKey = 0

}
