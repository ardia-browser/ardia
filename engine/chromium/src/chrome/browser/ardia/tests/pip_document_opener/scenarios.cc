#include "stubs.h"

#include "chrome/browser/picture_in_picture/picture_in_picture_window_manager.cc"

#include <cstdio>
#include <map>

namespace {

using Manager = PictureInPictureWindowManager;

class DocumentController final
    : public content::DocumentPictureInPictureWindowController {
 public:
  explicit DocumentController(content::WebContents* opener) : opener_(opener) {}

  void SetChildWebContents(content::WebContents* child_contents) override {
    child_ = child_contents;
  }
  void Show() override {}
  void Close(bool) override { child_ = nullptr; }
  void CloseAndFocusInitiator() override {
    FocusInitiator();
    Close(false);
  }
  void FocusInitiator() override {}
  content::WebContents* GetWebContents() override { return opener_; }
  content::WebContents* GetChildWebContents() override { return child_; }

 private:
  content::WebContents* opener_;
  content::WebContents* child_ = nullptr;
};

class VideoController final
    : public content::VideoPictureInPictureWindowController {
 public:
  explicit VideoController(content::WebContents* tab) : tab_(tab) {}

  void SetOnWindowCreatedNotifyObserversCallback(
      base::OnceClosure) override {}
  void Show() override { window_open = true; }
  void Close(bool) override { window_open = false; }
  void CloseAndFocusInitiator() override {
    FocusInitiator();
    Close(false);
  }
  void FocusInitiator() override { ++focused; }
  content::WebContents* GetWebContents() override { return tab_; }
  content::WebContents* GetChildWebContents() override { return nullptr; }

  bool window_open = true;
  int focused = 0;

 private:
  content::WebContents* tab_;
};

std::map<content::WebContents*, std::unique_ptr<DocumentController>> g_documents;
std::map<content::WebContents*, std::unique_ptr<VideoController>> g_videos;

template <class Controller, class Registry>
Controller* GetOrCreate(Registry& registry, content::WebContents* tab) {
  auto& slot = registry[tab];
  if (!slot) {
    slot = std::make_unique<Controller>(tab);
    tab->user_data.push_back([&registry, tab] { registry.erase(tab); });
  }
  return slot.get();
}

}

namespace content {

DocumentPictureInPictureWindowController*
PictureInPictureWindowController::GetOrCreateDocumentPictureInPictureController(
    WebContents* web_contents) {
  return GetOrCreate<DocumentController>(g_documents, web_contents);
}

VideoPictureInPictureWindowController*
PictureInPictureWindowController::GetOrCreateVideoPictureInPictureController(
    WebContents* web_contents) {
  return GetOrCreate<VideoController>(g_videos, web_contents);
}

}

namespace {

struct World {
  ~World() {
    g_documents.clear();
    g_videos.clear();
  }

  content::WebContents opener{"tab A, which opened a document PiP"};
  content::WebContents document_window{"tab A's document PiP window"};
  content::WebContents video_tab{"tab B, whose video went into PiP"};
  Manager manager;
};

enum class DocumentEnds {
  kByWindowUi,
  kByItsOwnWindow,
  kReplacedByVideo,
};

enum class VideoExit {
  kCloseButton,
  kBackToTabButton,
  kReturnToTab,
};

const char* Name(DocumentEnds ends) {
  switch (ends) {
    case DocumentEnds::kByWindowUi:
      return "document PiP closed from its window";
    case DocumentEnds::kByItsOwnWindow:
      return "document PiP closed by the page";
    case DocumentEnds::kReplacedByVideo:
      return "document PiP left open";
  }
  return "";
}

const char* Name(VideoExit exit) {
  switch (exit) {
    case VideoExit::kCloseButton:
      return "close button";
    case VideoExit::kBackToTabButton:
      return "back to tab button";
    case VideoExit::kReturnToTab:
      return "return to the tab";
  }
  return "";
}

void OpenDocumentPip(World& world) {
  world.manager.EnterDocumentPictureInPicture(&world.opener,
                                              &world.document_window);
}

bool ExitLikeArdia(World& world, VideoExit exit) {
  switch (exit) {
    case VideoExit::kCloseButton:
      return world.manager.ExitPictureInPictureViaWindowUi(
          Manager::UiBehavior::kCloseWindowOnly);
    case VideoExit::kBackToTabButton:
      return world.manager.ExitPictureInPictureViaWindowUi(
          Manager::UiBehavior::kCloseWindowAndFocusOpener);
    case VideoExit::kReturnToTab:
      if (world.manager.GetWebContents() == &world.video_tab) {
        return world.manager.ExitPictureInPicture();
      }
      return false;
  }
  return false;
}

bool VideoPipSurvivesTheDocumentOpenerClosing(DocumentEnds ends,
                                              VideoExit exit) {
  World world;
  OpenDocumentPip(world);
  if (ends == DocumentEnds::kByWindowUi) {
    world.manager.ExitPictureInPictureViaWindowUi(
        Manager::UiBehavior::kCloseWindowAndPauseVideo);
  } else if (ends == DocumentEnds::kByItsOwnWindow) {
    g_documents[&world.opener]->Close(true);
  }
  world.manager.EnterVideoPictureInPicture(&world.video_tab);
  VideoController* video = g_videos[&world.video_tab].get();
  world.opener.Destroy();

  const bool handled = ExitLikeArdia(world, exit);
  const bool focused_tab = exit != VideoExit::kBackToTabButton ||
                           video->focused == 1;
  const bool ok = handled && !video->window_open && focused_tab;
  std::printf("%s; video PiP in tab B; tab A closes: %s handled=%d "
              "window_open=%d%s\n",
              Name(ends), Name(exit), handled, video->window_open,
              ok ? "" : "  FAIL");
  return ok;
}

bool VideoPipClosesWithoutAnyDocumentPip(VideoExit exit) {
  World world;
  world.manager.EnterVideoPictureInPicture(&world.video_tab);
  VideoController* video = g_videos[&world.video_tab].get();

  const bool handled = ExitLikeArdia(world, exit);
  const bool ok = handled && !video->window_open;
  std::printf("video PiP alone: %s handled=%d window_open=%d%s\n", Name(exit),
              handled, video->window_open, ok ? "" : "  FAIL");
  return ok;
}

bool DocumentPipEndsWhenItsOpenerCloses() {
  World world;
  OpenDocumentPip(world);
  world.opener.Destroy();

  const bool ok = !world.manager.IsInPictureInPicture() &&
                  world.manager.GetWebContents() == nullptr;
  std::printf("document PiP open; tab A closes: in_pip=%d%s\n",
              world.manager.IsInPictureInPicture(), ok ? "" : "  FAIL");
  return ok;
}

bool ReopenedDocumentPipEndsWhenItsOpenerCloses() {
  World world;
  OpenDocumentPip(world);
  world.manager.ExitPictureInPictureViaWindowUi(
      Manager::UiBehavior::kCloseWindowAndPauseVideo);
  content::WebContents second_window{"tab A's second document PiP window"};
  world.manager.EnterDocumentPictureInPicture(&world.opener, &second_window);
  const bool reopened = world.manager.GetChildWebContents() == &second_window;
  world.opener.Destroy();

  const bool ok = reopened && !world.manager.IsInPictureInPicture();
  std::printf("document PiP reopened; tab A closes: reopened=%d "
              "in_pip=%d%s\n",
              reopened, world.manager.IsInPictureInPicture(),
              ok ? "" : "  FAIL");
  return ok;
}

}

int main() {
  bool ok = true;
  for (DocumentEnds ends :
       {DocumentEnds::kByWindowUi, DocumentEnds::kByItsOwnWindow,
        DocumentEnds::kReplacedByVideo}) {
    for (VideoExit exit : {VideoExit::kCloseButton, VideoExit::kBackToTabButton,
                           VideoExit::kReturnToTab}) {
      ok &= VideoPipSurvivesTheDocumentOpenerClosing(ends, exit);
    }
  }
  for (VideoExit exit : {VideoExit::kCloseButton, VideoExit::kBackToTabButton,
                         VideoExit::kReturnToTab}) {
    ok &= VideoPipClosesWithoutAnyDocumentPip(exit);
  }
  ok &= DocumentPipEndsWhenItsOpenerCloses();
  ok &= ReopenedDocumentPipEndsWhenItsOpenerCloses();
  if (!ok) {
    return 1;
  }
  std::puts("pip document opener scenarios passed");
  return 0;
}
