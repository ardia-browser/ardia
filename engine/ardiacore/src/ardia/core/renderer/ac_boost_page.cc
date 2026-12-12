#include "ardia/core/renderer/ac_boost_page.h"

#include <utility>

#include "content/public/common/isolated_world_ids.h"
#include "content/public/renderer/render_frame.h"
#include "third_party/blink/public/platform/scheduler/web_agent_group_scheduler.h"
#include "third_party/blink/public/platform/web_string.h"
#include "third_party/blink/public/platform/web_url.h"
#include "third_party/blink/public/web/web_document.h"
#include "third_party/blink/public/web/web_local_frame.h"
#include "third_party/blink/public/web/web_script_source.h"
#include "url/gurl.h"
#include "v8/include/v8-isolate.h"
#include "v8/include/v8-local-handle.h"

namespace ardiacore {

namespace {

constexpr char kBoostSheetKey[] = "ardia-boost";

}

BoostPage::BoostPage() = default;
BoostPage::~BoostPage() = default;

void BoostPage::RunAtDocumentStart(content::RenderFrame* frame) {
  sheet_inserted_ = false;
  Pending next = pending_.value_or(Pending());
  pending_.reset();
  css_ = std::move(next.css);
  scripts_ = std::move(next.scripts);
  ApplyStyle(frame);
  document_started_ = true;
}

void BoostPage::RunAtDocumentEnd(content::RenderFrame* frame) {
  std::vector<std::string> scripts = std::move(scripts_);
  scripts_.clear();
  blink::WebLocalFrame* web_frame = frame->GetWebFrame();
  base::WeakPtr<BoostPage> alive = weak_factory_.GetWeakPtr();
  for (const std::string& script : scripts) {
    v8::HandleScope handle_scope(
        web_frame->GetAgentGroupScheduler()->Isolate());
    web_frame->ExecuteScriptInIsolatedWorldAndReturnValue(
        ISOLATED_WORLD_ID_CHROME_INTERNAL,
        blink::WebScriptSource(blink::WebString::FromUtf8(script),
                               blink::WebURL(GURL("ardia://boost"))),
        blink::BackForwardCacheAware::kAllow);
    if (!alive) {
      return;
    }
  }
}

void BoostPage::Set(content::RenderFrame* frame,
                    const std::string& css,
                    const std::vector<std::string>& scripts,
                    bool next_document) {
  if (next_document) {
    document_started_ = false;
    pending_ = Pending{css, scripts};
    return;
  }
  css_ = css;
  if (pending_) {
    pending_->css = css;
  }
  if (document_started_) {
    ApplyStyle(frame);
  }
}

void BoostPage::ApplyStyle(content::RenderFrame* frame) {
  blink::WebDocument document = frame->GetWebFrame()->GetDocument();
  const blink::WebString key = blink::WebString::FromUtf8(kBoostSheetKey);
  if (sheet_inserted_) {
    document.RemoveInsertedStyleSheet(key, blink::WebCssOrigin::kUser);
    sheet_inserted_ = false;
  }
  if (css_.empty()) {
    return;
  }
  document.InsertStyleSheet(blink::WebString::FromUtf8(css_), &key,
                            blink::WebCssOrigin::kUser);
  sheet_inserted_ = true;
}

}
