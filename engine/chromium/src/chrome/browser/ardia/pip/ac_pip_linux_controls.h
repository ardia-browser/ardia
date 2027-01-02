// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_PIP_AC_PIP_LINUX_CONTROLS_H_
#define CHROME_BROWSER_ARDIA_PIP_AC_PIP_LINUX_CONTROLS_H_

#include <optional>

#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/views/controls/button/button.h"

namespace content {
class WebContents;
}

namespace gfx {
class Canvas;
}

class ArdiaVideoOverlayWindow;

extern std::optional<double> (*g_ardia_pip_get_volume)(
    content::WebContents* contents);
extern bool (*g_ardia_pip_set_volume)(content::WebContents* contents,
                                      double volume);

void RegisterArdiaLinuxPipWindow(ArdiaVideoOverlayWindow* window);
void UnregisterArdiaLinuxPipWindow(ArdiaVideoOverlayWindow* window);
void NotifyArdiaPictureInPictureVolumeChanged(
    content::WebContents* contents,
    std::optional<double> volume);

class ArdiaMuteButton : public views::Button {
  METADATA_HEADER(ArdiaMuteButton, views::Button)

 public:
  explicit ArdiaMuteButton(PressedCallback callback);
  ArdiaMuteButton(const ArdiaMuteButton&) = delete;
  ArdiaMuteButton& operator=(const ArdiaMuteButton&) = delete;
  ~ArdiaMuteButton() override;

  void SetMuted(bool muted);
  bool muted() const { return muted_; }

 protected:
  void OnPaintBackground(gfx::Canvas* canvas) override;
  void PaintButtonContents(gfx::Canvas* canvas) override;

 private:
  void UpdateAccessibleState();

  bool muted_ = false;
};

class ArdiaVolumeStepButton : public views::Button {
  METADATA_HEADER(ArdiaVolumeStepButton, views::Button)

 public:
  enum class Direction { kDown, kUp };

  ArdiaVolumeStepButton(Direction direction, PressedCallback callback);
  ArdiaVolumeStepButton(const ArdiaVolumeStepButton&) = delete;
  ArdiaVolumeStepButton& operator=(const ArdiaVolumeStepButton&) = delete;
  ~ArdiaVolumeStepButton() override;

 protected:
  void OnPaintBackground(gfx::Canvas* canvas) override;
  void PaintButtonContents(gfx::Canvas* canvas) override;

 private:
  Direction direction_;
};

#endif
