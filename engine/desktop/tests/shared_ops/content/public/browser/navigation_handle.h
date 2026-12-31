#pragma once
#include <cstdint>
#include "net/base/net_errors.h"
#include "net/http/http_response_headers.h"
#include "url/gurl.h"
namespace content {
class NavigationEntry;
class NavigationHandle {
 public:
  bool primary = true;
  bool committed = false;
  bool same_document = false;
  bool error_page = false;
  bool IsInPrimaryMainFrame() const { return primary; }
  bool HasCommitted() const { return committed; }
  bool IsSameDocument() const { return same_document; }
  bool IsDownload() const { return false; }
  bool IsErrorPage() const { return error_page; }
  int64_t GetNavigationId() const { return 0; }
  NavigationEntry* GetNavigationEntry() const { return nullptr; }
  const GURL& GetURL() const { return url_; }
  const net::HttpResponseHeaders* GetResponseHeaders() const { return nullptr; }
  net::Error GetNetErrorCode() const { return net::OK; }
  GURL url_;
};
}
