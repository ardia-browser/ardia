#ifndef ARDIA_CORE_RENDERER_AC_BOOST_PAGE_H_
#define ARDIA_CORE_RENDERER_AC_BOOST_PAGE_H_

#include <optional>
#include <string>
#include <vector>

#include "base/memory/weak_ptr.h"

namespace content {
class RenderFrame;
}

namespace ardiacore {

class BoostPage {
 public:
  BoostPage();
  ~BoostPage();

  void RunAtDocumentStart(content::RenderFrame* frame);
  void RunAtDocumentEnd(content::RenderFrame* frame);
  void Set(content::RenderFrame* frame,
           const std::string& css,
           const std::vector<std::string>& scripts,
           bool next_document);

 private:
  struct Pending {
    std::string css;
    std::vector<std::string> scripts;
  };

  void ApplyStyle(content::RenderFrame* frame);

  std::optional<Pending> pending_;
  std::string css_;
  std::vector<std::string> scripts_;
  bool sheet_inserted_ = false;
  bool document_started_ = false;
  base::WeakPtrFactory<BoostPage> weak_factory_{this};
};

}

#endif
