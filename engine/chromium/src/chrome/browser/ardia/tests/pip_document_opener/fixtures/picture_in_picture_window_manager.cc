// Copyright 2018 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

class PictureInPictureWindowManager::VideoWebContentsObserver final
    : public content::WebContentsObserver {
 public:
  VideoWebContentsObserver(PictureInPictureWindowManager* owner,
                           content::WebContents* web_contents)
      : content::WebContentsObserver(web_contents), owner_(owner) {}

  ~VideoWebContentsObserver() final = default;

  void PrimaryPageChanged(content::Page& page) final {
    owner_->CloseWindowInternal();
  }

  void WebContentsDestroyed() final { owner_->CloseWindowInternal(); }

 private:
  raw_ptr<PictureInPictureWindowManager> owner_ = nullptr;
};

class PictureInPictureWindowManager::DocumentWebContentsObserver final
    : public content::WebContentsObserver {
 public:
  DocumentWebContentsObserver(PictureInPictureWindowManager* owner,
                              content::WebContents* web_contents)
      : content::WebContentsObserver(web_contents), owner_(owner) {}

  ~DocumentWebContentsObserver() final = default;

  void WebContentsDestroyed() final { owner_->DocumentWebContentsDestroyed(); }

 private:
  raw_ptr<PictureInPictureWindowManager> owner_ = nullptr;
};

void PictureInPictureWindowManager::EnterPictureInPictureWithController(
    content::PictureInPictureWindowController* pip_window_controller) {
  if (pip_window_controller_)
    CloseWindowInternal();

  pip_window_controller_ = pip_window_controller;

  pip_window_controller_->Show();

#if !BUILDFLAG(IS_ANDROID)
  if (number_of_existing_scoped_disallow_picture_in_pictures_ > 0) {
    ExitPictureInPictureSoon();
    RecordPictureInPictureDisallowed(
        PictureInPictureDisallowedType::kNewWindowClosed);
  }

  MaybeRecordPictureInPictureChanged(true);
#endif
}

void PictureInPictureWindowManager::EnterDocumentPictureInPicture(
    content::WebContents* parent_web_contents,
    content::WebContents* child_web_contents) {
  if (pip_window_controller_)
    CloseWindowInternal();

  document_web_contents_observer_ =
      std::make_unique<DocumentWebContentsObserver>(this, parent_web_contents);

  auto* controller = content::PictureInPictureWindowController::
      GetOrCreateDocumentPictureInPictureController(parent_web_contents);

  controller->SetChildWebContents(child_web_contents);

  EnterPictureInPictureWithController(controller);

  NotifyObserversOnEnterPictureInPicture();
}

content::PictureInPictureResult
PictureInPictureWindowManager::EnterVideoPictureInPicture(
    content::WebContents* web_contents) {
  if (web_contents && GetChildWebContents() == web_contents) {
    return content::PictureInPictureResult::kNotSupported;
  }

  if (!pip_window_controller_ ||
      pip_window_controller_->GetWebContents() != web_contents ||
      !pip_window_controller_->GetWebContents()->HasPictureInPictureVideo()) {
    if (pip_window_controller_) {
      base::WeakPtr<content::WebContents> weak_web_contents =
          web_contents->GetWeakPtr();
      CloseWindowInternal();
      if (!weak_web_contents) {
        return content::PictureInPictureResult::kNotSupported;
      }
    }

    CreateWindowInternal(web_contents);
  }

#if !BUILDFLAG(IS_ANDROID)
  MaybeRecordPictureInPictureChanged(true);
#endif

  return content::PictureInPictureResult::kSuccess;
}

bool PictureInPictureWindowManager::ExitPictureInPictureViaWindowUi(
    UiBehavior behavior) {
  if (!pip_window_controller_) {
    return false;
  }

#if !BUILDFLAG(IS_ANDROID)
  if (auto* tab_helper = AutoPictureInPictureTabHelper::FromWebContents(
          pip_window_controller_->GetWebContents())) {
    tab_helper->OnUserClosedWindow();
  }
#endif

  switch (behavior) {
    case UiBehavior::kCloseWindowOnly:
      pip_window_controller_->Close(false);
      break;
    case UiBehavior::kCloseWindowAndPauseVideo:
      pip_window_controller_->Close(true);
      break;
    case UiBehavior::kCloseWindowAndFocusOpener:
      pip_window_controller_->CloseAndFocusInitiator();
      break;
  }

#if !BUILDFLAG(IS_ANDROID)
  MaybeRecordPictureInPictureChanged(false);
#endif

  return true;
}

bool PictureInPictureWindowManager::ExitPictureInPicture() {
  if (pip_window_controller_) {
    CloseWindowInternal();
    return true;
  }

#if !BUILDFLAG(IS_ANDROID)
  MaybeRecordPictureInPictureChanged(false);
#endif

  return false;
}

void PictureInPictureWindowManager::FocusInitiator() {
  if (pip_window_controller_)
    pip_window_controller_->FocusInitiator();
}

bool PictureInPictureWindowManager::IsInPictureInPicture() const {
  return pip_window_controller_ != nullptr;
}

content::WebContents* PictureInPictureWindowManager::GetWebContents() const {
  if (!pip_window_controller_)
    return nullptr;

  return pip_window_controller_->GetWebContents();
}

content::WebContents* PictureInPictureWindowManager::GetChildWebContents()
    const {
  if (!pip_window_controller_)
    return nullptr;

  return pip_window_controller_->GetChildWebContents();
}

void PictureInPictureWindowManager::CreateWindowInternal(
    content::WebContents* web_contents) {
  video_web_contents_observer_ =
      std::make_unique<VideoWebContentsObserver>(this, web_contents);
  auto* video_pip_window_controller =
      content::PictureInPictureWindowController::
          GetOrCreateVideoPictureInPictureController(web_contents);

  video_pip_window_controller->SetOnWindowCreatedNotifyObserversCallback(
      base::BindOnce(&PictureInPictureWindowManager::
                         NotifyObserversOnEnterPictureInPicture,
                     base::Unretained(this)));
  pip_window_controller_ = video_pip_window_controller;

#if !BUILDFLAG(IS_ANDROID)
  if (number_of_existing_scoped_disallow_picture_in_pictures_ > 0) {
    ExitPictureInPictureSoon();
    RecordPictureInPictureDisallowed(
        PictureInPictureDisallowedType::kNewWindowClosed);
  }
#endif
}

void PictureInPictureWindowManager::CloseWindowInternal() {
  video_web_contents_observer_.reset();

#if !BUILDFLAG(IS_ANDROID)
  if (document_pip_host_) {
    document_pip_host_->Close();
    document_pip_host_ = nullptr;
  }
#endif

  if (pip_window_controller_) {
    pip_window_controller_->Close(false);
    pip_window_controller_ = nullptr;
  }

  NotifyObserversOnExitPictureInPicture();

  opener_display_.reset();

#if !BUILDFLAG(IS_ANDROID)
  MaybeRecordPictureInPictureChanged(false);
#endif
}

bool PictureInPictureWindowManager::IsPictureInPictureDisabled() const {
#if !BUILDFLAG(IS_ANDROID)
  return number_of_existing_scoped_disallow_picture_in_pictures_ > 0;
#else
  return false;
#endif
}

#if BUILDFLAG(IS_MAC)
void PictureInPictureWindowManager::OnAnyBrowserEnteredFullscreen() {
  if (picture_in_picture_window_) {
    picture_in_picture_window_->OnAnyBrowserEnteredFullscreen();
  }
}
#endif

void PictureInPictureWindowManager::DocumentWebContentsDestroyed() {
  document_web_contents_observer_.reset();
  if (pip_window_controller_)
    pip_window_controller_ = nullptr;
}
