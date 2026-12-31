#pragma once
#include <string>
#include <vector>
#include "base/functional/callback.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/page.h"
#include "url/gurl.h"
#include "url/origin.h"
namespace content {
class RenderWidgetHost;
class RenderFrameHost {
 public:
  GlobalRenderFrameHostId GetGlobalId() const { return id; }
  bool IsRenderFrameLive() const { return live; }
  bool IsActive() const { return true; }
  Page& GetPage() { return page_; }
  const GURL& GetLastCommittedURL() const { return url_; }
  const url::Origin& GetLastCommittedOrigin() const { return origin_; }
  RenderFrameHost* GetParentOrOuterDocument() { return nullptr; }
  RenderFrameHost* GetParent() { return nullptr; }
  RenderWidgetHost* GetRenderWidgetHost() { return nullptr; }
  template <typename Fn>
  void ForEachRenderFrameHost(Fn&& fn) { fn(this); }
  void ExecuteJavaScriptInIsolatedWorld(const std::u16string& script, base::OnceClosure, int) {
    executed_scripts_.push_back(script);
  }
  GlobalRenderFrameHostId id;
  bool live = true;
  Page page_;
  GURL url_;
  url::Origin origin_;
  std::vector<std::u16string> executed_scripts_;
};
}
