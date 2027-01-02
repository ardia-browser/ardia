#pragma once
#include <cstdint>
namespace content {
class RenderFrameHost {
 public:
  void CommitNewDocument() { ++document_id; }
  uint64_t document_id = 0;
};
}
