// Copyright 2026 Ardia. Apache-2.0.

#include "chrome/browser/ardia/pip/ac_pip_linux_controls.h"

#include <algorithm>
#include <cmath>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/no_destructor.h"
#include "base/strings/utf_string_conversions.h"
#include "cc/paint/paint_flags.h"
#include "chrome/browser/ardia/pip/ac_pip_controls.h"
#include "chrome/browser/ardia/pip/ac_pip_window.h"
#include "chrome/browser/ui/color/chrome_color_id.h"
#include "chrome/browser/ui/views/overlay/simple_overlay_window_image_button.h"
#include "third_party/skia/include/core/SkPath.h"
#include "third_party/skia/include/core/SkPathBuilder.h"
#include "ui/base/hit_test.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/events/event.h"
#include "ui/events/keycodes/keyboard_codes.h"
#include "ui/gfx/canvas.h"
#include "ui/gfx/font_list.h"
#include "ui/gfx/geometry/point_f.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/gfx/text_constants.h"
#include "ui/views/accessibility/view_accessibility.h"
#include "ui/views/animation/ink_drop.h"
#include "ui/views/controls/label.h"

std::optional<double> (*g_ardia_pip_get_volume)(
    content::WebContents* contents) = nullptr;
bool (*g_ardia_pip_set_volume)(content::WebContents* contents,
                               double volume) = nullptr;

namespace {

std::vector<ArdiaVideoOverlayWindow*>& LinuxPipWindows() {
  static base::NoDestructor<std::vector<ArdiaVideoOverlayWindow*>> windows;
  return *windows;
}

void PaintControlBackground(const views::Button& button, gfx::Canvas* canvas) {
  const bool active = button.GetState() == views::Button::STATE_HOVERED ||
                      button.GetState() == views::Button::STATE_PRESSED;
  cc::PaintFlags flags;
  flags.setAntiAlias(true);
  flags.setColor(SkColorSetA(SK_ColorWHITE, active ? 0x21 : 0x17));
  canvas->DrawRoundRect(gfx::RectF(button.GetLocalBounds()), 6, flags);
}

cc::PaintFlags StrokeFlags(float width) {
  cc::PaintFlags flags;
  flags.setAntiAlias(true);
  flags.setColor(SK_ColorWHITE);
  flags.setStyle(cc::PaintFlags::kStroke_Style);
  flags.setStrokeWidth(width);
  flags.setStrokeCap(cc::PaintFlags::kRound_Cap);
  return flags;
}

void TurnOffInkDrop(views::Button* button) {
  views::InkDrop::Get(button)->SetMode(views::InkDropHost::InkDropMode::OFF);
}

}

void RegisterArdiaLinuxPipWindow(ArdiaVideoOverlayWindow* window) {
  auto& windows = LinuxPipWindows();
  if (std::ranges::find(windows, window) == windows.end()) {
    windows.push_back(window);
  }
}

void UnregisterArdiaLinuxPipWindow(ArdiaVideoOverlayWindow* window) {
  std::erase(LinuxPipWindows(), window);
}

void NotifyArdiaPictureInPictureVolumeChanged(
    content::WebContents* contents,
    std::optional<double> volume) {
  if (!contents) {
    return;
  }
  const std::vector<ArdiaVideoOverlayWindow*> snapshot = LinuxPipWindows();
  for (ArdiaVideoOverlayWindow* window : snapshot) {
    if (std::ranges::find(LinuxPipWindows(), window) ==
        LinuxPipWindows().end()) {
      continue;
    }
    window->OnLinuxVolumeChanged(contents, volume);
  }
}

ArdiaMuteButton::ArdiaMuteButton(PressedCallback callback)
    : views::Button(std::move(callback)) {
  TurnOffInkDrop(this);
  UpdateAccessibleState();
}

ArdiaMuteButton::~ArdiaMuteButton() = default;

void ArdiaMuteButton::SetMuted(bool muted) {
  if (muted_ == muted) {
    return;
  }
  muted_ = muted;
  UpdateAccessibleState();
  SchedulePaint();
}

void ArdiaMuteButton::UpdateAccessibleState() {
  const std::u16string label = muted_ ? u"Unmute" : u"Mute";
  SetTooltipText(label);
  GetViewAccessibility().SetName(label);
}

void ArdiaMuteButton::OnPaintBackground(gfx::Canvas* canvas) {
  PaintControlBackground(*this, canvas);
}

void ArdiaMuteButton::PaintButtonContents(gfx::Canvas* canvas) {
  const gfx::PointF center = gfx::RectF(GetLocalBounds()).CenterPoint();
  const float ox = center.x() - 10.0f;
  const float oy = center.y() - 10.0f;

  cc::PaintFlags fill;
  fill.setAntiAlias(true);
  fill.setColor(SK_ColorWHITE);
  const SkPath speaker = SkPathBuilder()
                             .moveTo(ox + 3.0f, oy + 7.5f)
                             .lineTo(ox + 6.5f, oy + 7.5f)
                             .lineTo(ox + 10.5f, oy + 4.0f)
                             .lineTo(ox + 10.5f, oy + 16.0f)
                             .lineTo(ox + 6.5f, oy + 12.5f)
                             .lineTo(ox + 3.0f, oy + 12.5f)
                             .close()
                             .detach();
  canvas->DrawPath(speaker, fill);

  const cc::PaintFlags stroke = StrokeFlags(1.5f);
  if (muted_) {
    canvas->DrawLine(gfx::PointF(ox + 13.0f, oy + 7.5f),
                     gfx::PointF(ox + 17.5f, oy + 12.0f), stroke);
    canvas->DrawLine(gfx::PointF(ox + 17.5f, oy + 7.5f),
                     gfx::PointF(ox + 13.0f, oy + 12.0f), stroke);
    return;
  }

  const SkPath inner_wave =
      SkPathBuilder()
          .arcTo(SkRect::MakeLTRB(ox + 9.5f, oy + 6.5f, ox + 15.5f, oy + 13.5f),
                 -45.0f, 90.0f, true)
          .detach();
  const SkPath outer_wave =
      SkPathBuilder()
          .arcTo(SkRect::MakeLTRB(ox + 8.0f, oy + 4.0f, ox + 18.0f, oy + 16.0f),
                 -45.0f, 90.0f, true)
          .detach();
  canvas->DrawPath(inner_wave, stroke);
  canvas->DrawPath(outer_wave, stroke);
}

BEGIN_METADATA(ArdiaMuteButton)
END_METADATA

ArdiaVolumeStepButton::ArdiaVolumeStepButton(Direction direction,
                                             PressedCallback callback)
    : views::Button(std::move(callback)), direction_(direction) {
  TurnOffInkDrop(this);
  const std::u16string label =
      direction_ == Direction::kUp ? u"Volume up" : u"Volume down";
  SetTooltipText(label);
  GetViewAccessibility().SetName(label);
}

ArdiaVolumeStepButton::~ArdiaVolumeStepButton() = default;

void ArdiaVolumeStepButton::OnPaintBackground(gfx::Canvas* canvas) {
  PaintControlBackground(*this, canvas);
}

void ArdiaVolumeStepButton::PaintButtonContents(gfx::Canvas* canvas) {
  const gfx::PointF center = gfx::RectF(GetLocalBounds()).CenterPoint();
  const cc::PaintFlags stroke = StrokeFlags(1.5f);
  canvas->DrawLine(gfx::PointF(center.x() - 4.5f, center.y()),
                   gfx::PointF(center.x() + 4.5f, center.y()), stroke);
  if (direction_ == Direction::kUp) {
    canvas->DrawLine(gfx::PointF(center.x(), center.y() - 4.5f),
                     gfx::PointF(center.x(), center.y() + 4.5f), stroke);
  }
}

BEGIN_METADATA(ArdiaVolumeStepButton)
END_METADATA

namespace {

bool HasKnownDuration(bool live, base::TimeDelta duration) {
  return !live && duration.is_positive() && !duration.is_max();
}

gfx::Rect ToRect(const ardia_pip_linux::Box& box) {
  return gfx::Rect(box.x, box.y, box.width, box.height);
}

}

void ArdiaVideoOverlayWindow::InitLinuxControls() {
  RegisterArdiaLinuxPipWindow(this);
}

void ArdiaVideoOverlayWindow::TeardownLinuxControls() {
  UnregisterArdiaLinuxPipWindow(this);
}

void ArdiaVideoOverlayWindow::OnProgressBarChanged() {
  SyncLinuxTimeLabel();
}

void ArdiaVideoOverlayWindow::OnLinuxMediaPositionChanged(
    base::TimeDelta previous_duration) {
  if (HasKnownDuration(is_live_, previous_duration) !=
      HasKnownDuration(is_live_, position_.duration())) {
    OnUpdateControlsBounds();
  } else {
    SyncLinuxTimeLabel();
  }
}

void ArdiaVideoOverlayWindow::SetMediaMuted(bool muted) {
  VideoOverlayWindowViews::SetMediaMuted(muted);
  SyncLinuxVolumeUi(muted);
}

bool ArdiaVideoOverlayWindow::PointerOnLinuxControl(
    const gfx::Point& pointer) const {
  const views::View* controls[] = {
      ac_time_label_.get(),         ac_mute_button_.get(),
      ac_volume_down_button_.get(), ac_volume_label_.get(),
      ac_volume_up_button_.get(),
  };
  for (const views::View* control : controls) {
    if (control && control->GetVisible() &&
        control->GetMirroredBounds().Contains(pointer)) {
      return true;
    }
  }
  return false;
}

void ArdiaVideoOverlayWindow::SetUpLinuxControls() {
  ac_progress_bar_->SetTickCallback(base::BindRepeating(
      &ArdiaVideoOverlayWindow::SyncLinuxTimeLabel, base::Unretained(this)));
  auto make_label = [](gfx::HorizontalAlignment align) {
    auto label = std::make_unique<views::Label>(std::u16string());
    label->SetFontList(gfx::FontList().DeriveWithSizeDelta(
        12 - gfx::FontList().GetFontSize()));
    label->SetEnabledColor(kColorPipWindowForeground);
    label->SetBackgroundColor(SK_ColorTRANSPARENT);
    label->SetAutoColorReadabilityEnabled(false);
    label->SetHorizontalAlignment(align);
    return label;
  };
  ac_time_label_ = playback_controls_container_view_->AddChildView(
      make_label(gfx::ALIGN_LEFT));
  ac_mute_button_ = playback_controls_container_view_->AddChildView(
      std::make_unique<ArdiaMuteButton>(base::BindRepeating(
          &ArdiaVideoOverlayWindow::ToggleLinuxMute, base::Unretained(this))));
  ac_volume_down_button_ = playback_controls_container_view_->AddChildView(
      std::make_unique<ArdiaVolumeStepButton>(
          ArdiaVolumeStepButton::Direction::kDown,
          base::BindRepeating(&ArdiaVideoOverlayWindow::NudgeLinuxVolume,
                              base::Unretained(this), -1)));
  ac_volume_label_ = playback_controls_container_view_->AddChildView(
      make_label(gfx::ALIGN_CENTER));
  ac_volume_up_button_ = playback_controls_container_view_->AddChildView(
      std::make_unique<ArdiaVolumeStepButton>(
          ArdiaVolumeStepButton::Direction::kUp,
          base::BindRepeating(&ArdiaVideoOverlayWindow::NudgeLinuxVolume,
                              base::Unretained(this), 1)));
}

void ArdiaVideoOverlayWindow::HideLinuxControls() {
  if (!ac_time_label_) {
    return;
  }
  ac_time_label_->SetVisible(false);
  ac_mute_button_->SetVisible(false);
  ac_volume_down_button_->SetVisible(false);
  ac_volume_label_->SetVisible(false);
  ac_volume_up_button_->SetVisible(false);
}

void ArdiaVideoOverlayWindow::LayoutLinuxControls(const gfx::Size& size) {
  const bool has_duration = HasKnownDuration(is_live_, position_.duration());
  ac_progress_bar_->SetVisible(has_duration);
  if (!ac_time_label_) {
    return;
  }
  const ardia_pip_linux::Layout linux_layout = ardia_pip_linux::LayoutFor(
      size.width(), size.height(), is_live_, has_duration,
      ac_volume_.has_value());
  ac_time_label_->SetBoundsRect(ToRect(linux_layout.time_label));
  ac_time_label_->SetVisible(linux_layout.shows_time);
  ac_mute_button_->SetBoundsRect(ToRect(linux_layout.mute));
  ac_mute_button_->SetVisible(linux_layout.shows_mute);
  ac_volume_down_button_->SetBoundsRect(ToRect(linux_layout.volume_down));
  ac_volume_down_button_->SetVisible(linux_layout.shows_volume);
  ac_volume_label_->SetBoundsRect(ToRect(linux_layout.volume_label));
  ac_volume_label_->SetVisible(linux_layout.shows_volume);
  ac_volume_up_button_->SetBoundsRect(ToRect(linux_layout.volume_up));
  ac_volume_up_button_->SetVisible(linux_layout.shows_volume);
  SyncLinuxTimeLabel();
  SyncLinuxVolumeUi();
}

int ArdiaVideoOverlayWindow::GetNonClientComponent(const gfx::Point& point) {
  if (CanHandleInput() && !IsOverlayViewShown() && AreControlsVisible() &&
      !vc_controls_container_view_->GetVisible() &&
      HitTestsLinuxControls(point)) {
    return HTCLIENT;
  }
  return VideoOverlayWindowViews::GetNonClientComponent(point);
}

void ArdiaVideoOverlayWindow::OnLinuxVolumeChanged(
    content::WebContents* contents,
    std::optional<double> volume) {
  if (!controller_ || controller_->GetWebContents() != contents) {
    return;
  }
  const bool had_volume = ac_volume_.has_value();
  ac_volume_ = volume;
  if (volume && *volume > 0.0) {
    ac_last_audible_volume_ = ardia_pip_linux::ClampVolume(*volume);
  }
  if (had_volume != ac_volume_.has_value()) {
    OnUpdateControlsBounds();
  }
  SyncLinuxVolumeUi();
}

void ArdiaVideoOverlayWindow::OnWindowShown() {
  ac_wheel_.Reset();
  RefreshLinuxVolume();
}

void ArdiaVideoOverlayWindow::OnWindowHidden() {
  ac_wheel_.Reset();
}

bool ArdiaVideoOverlayWindow::HandleControlsMouseEvent(ui::MouseEvent* event) {
  if (event->type() != ui::EventType::kMousewheel ||
      vc_controls_container_view_->GetVisible() || IsOverlayViewShown()) {
    return false;
  }
  const ui::MouseWheelEvent* wheel = event->AsMouseWheelEvent();
  const int delta = wheel->y_offset();
  if (delta == 0) {
    return false;
  }
  const bool discrete =
      (std::abs(delta) % ardia_pip_linux::kWheelNotchDelta) == 0;
  const int64_t timestamp_ms =
      (wheel->time_stamp() - base::TimeTicks()).InMilliseconds();
  const int steps =
      ac_wheel_.OnWheel(static_cast<float>(delta), discrete, timestamp_ms);
  if (steps != 0) {
    NudgeLinuxVolume(steps);
  } else {
    RevealLinuxControls();
  }
  event->SetHandled();
  return true;
}

bool ArdiaVideoOverlayWindow::HandleControlsKeyEvent(ui::KeyEvent* event) {
  if (event->type() != ui::EventType::kKeyPressed ||
      vc_controls_container_view_->GetVisible() || IsOverlayViewShown() ||
      event->IsControlDown() || event->IsAltDown() || event->IsCommandDown()) {
    return false;
  }
  switch (event->key_code()) {
    case ui::VKEY_K:
      if (!show_play_pause_button_) {
        return false;
      }
      TogglePlayPause();
      RevealLinuxControls();
      event->SetHandled();
      return true;
    case ui::VKEY_M:
      ToggleLinuxMute();
      event->SetHandled();
      return true;
    case ui::VKEY_UP:
      NudgeLinuxVolume(1);
      event->SetHandled();
      return true;
    case ui::VKEY_DOWN:
      NudgeLinuxVolume(-1);
      event->SetHandled();
      return true;
    case ui::VKEY_LEFT:
      if (is_live_ || !replay_10_seconds_button_->GetVisible()) {
        return false;
      }
      Replay10Seconds();
      RevealLinuxControls();
      event->SetHandled();
      return true;
    case ui::VKEY_RIGHT:
      if (is_live_ || !forward_10_seconds_button_->GetVisible()) {
        return false;
      }
      Forward10Seconds();
      RevealLinuxControls();
      event->SetHandled();
      return true;
    default:
      return false;
  }
}

bool ArdiaVideoOverlayWindow::HandleControlsScrollEvent(
    ui::ScrollEvent* event) {
  if (event->type() != ui::EventType::kScroll ||
      vc_controls_container_view_->GetVisible() || IsOverlayViewShown()) {
    return false;
  }
  const float delta = event->y_offset();
  if (delta == 0.0f) {
    return false;
  }
  const int64_t timestamp_ms =
      (event->time_stamp() - base::TimeTicks()).InMilliseconds();
  const int steps = ac_wheel_.OnWheel(delta, false, timestamp_ms,
                                      ardia_pip_linux::kTouchScrollStep);
  if (steps != 0) {
    NudgeLinuxVolume(steps);
  } else {
    RevealLinuxControls();
  }
  event->SetHandled();
  return true;
}

bool ArdiaVideoOverlayWindow::HitTestsLinuxControls(
    const gfx::Point& point) const {
  const views::View* interactive[] = {
      ac_mute_button_.get(),
      ac_volume_down_button_.get(),
      ac_volume_up_button_.get(),
  };
  for (const views::View* control : interactive) {
    if (control && control->GetVisible() &&
        control->GetMirroredBounds().Contains(point)) {
      return true;
    }
  }
  return false;
}

void ArdiaVideoOverlayWindow::RefreshLinuxVolume() {
  content::WebContents* contents =
      controller_ ? controller_->GetWebContents() : nullptr;
  const bool had_volume = ac_volume_.has_value();
  ac_volume_ =
      contents && g_ardia_pip_get_volume ? g_ardia_pip_get_volume(contents)
                                         : std::nullopt;
  if (ac_volume_ && *ac_volume_ > 0.0) {
    ac_last_audible_volume_ = ardia_pip_linux::ClampVolume(*ac_volume_);
  }
  if (had_volume != ac_volume_.has_value()) {
    OnUpdateControlsBounds();
  }
  SyncLinuxVolumeUi();
}

void ArdiaVideoOverlayWindow::SyncLinuxVolumeUi(
    std::optional<bool> muted_override) {
  if (!ac_mute_button_ || !ac_volume_label_) {
    return;
  }
  const bool muted = muted_override.value_or(
      controller_ && controller_->GetWebContents() &&
      controller_->GetMuteStatus());
  const double level = ac_volume_.value_or(muted ? 0.0 : 1.0);
  const bool silent = muted || level <= 0.0;
  ac_mute_button_->SetMuted(silent);
  const std::string text = ardia_pip_linux::FormatVolumePercent(level, muted);
  if (text != ac_last_volume_text_) {
    ac_last_volume_text_ = text;
    ac_volume_label_->SetText(base::UTF8ToUTF16(text));
  }
}

void ArdiaVideoOverlayWindow::SyncLinuxTimeLabel() {
  if (!ac_time_label_) {
    return;
  }
  const base::TimeDelta duration = position_.duration();
  if (!HasKnownDuration(is_live_, duration)) {
    if (!ac_last_time_text_.empty()) {
      ac_last_time_text_.clear();
      ac_time_label_->SetText(std::u16string());
    }
    return;
  }
  const double total_seconds = duration.InSecondsF();
  const double elapsed_seconds =
      ac_progress_bar_->drag_fraction()
          ? *ac_progress_bar_->drag_fraction() * total_seconds
          : position_.GetPosition().InSecondsF();
  const std::string text =
      ardia_pip_linux::FormatElapsedTotal(elapsed_seconds, total_seconds);
  if (text != ac_last_time_text_) {
    ac_last_time_text_ = text;
    ac_time_label_->SetText(base::UTF8ToUTF16(text));
  }
}

void ArdiaVideoOverlayWindow::ToggleLinuxMute() {
  if (!CanHandleInput()) {
    return;
  }
  const bool muted = controller_->GetMuteStatus();
  if (muted) {
    controller_->RequestMute(false);
    if (ac_volume_ && *ac_volume_ <= 0.0 && ac_last_audible_volume_ > 0.0) {
      ac_volume_ = ac_last_audible_volume_;
    }
    SyncLinuxVolumeUi(false);
  } else if (ac_volume_ && *ac_volume_ <= 0.0 && g_ardia_pip_set_volume) {
    const double restored =
        ac_last_audible_volume_ > 0.0 ? ac_last_audible_volume_ : 0.5;
    if (g_ardia_pip_set_volume(controller_->GetWebContents(), restored)) {
      ac_volume_ = restored;
      SyncLinuxVolumeUi(false);
    }
  } else {
    controller_->RequestMute(true);
    SyncLinuxVolumeUi(true);
  }
  RevealLinuxControls();
}

void ArdiaVideoOverlayWindow::NudgeLinuxVolume(int steps) {
  if (!CanHandleInput() || steps == 0) {
    return;
  }
  content::WebContents* contents = controller_->GetWebContents();
  if (!ac_volume_ && g_ardia_pip_get_volume) {
    ac_volume_ = g_ardia_pip_get_volume(contents);
    if (ac_volume_) {
      OnUpdateControlsBounds();
    }
  }
  if (!ac_volume_ || !g_ardia_pip_set_volume) {
    RevealLinuxControls();
    return;
  }
  const bool muted = controller_->GetMuteStatus();
  const double next = ardia_pip_linux::StepVolume(*ac_volume_, muted, steps);
  if (g_ardia_pip_set_volume(contents, next)) {
    ac_volume_ = next;
    if (next > 0.0) {
      ac_last_audible_volume_ = next;
    }
    SyncLinuxVolumeUi(muted && next <= 0.0);
  }
  RevealLinuxControls();
}

void ArdiaVideoOverlayWindow::RevealLinuxControls() {
  UpdateControlsVisibility(true);
  hide_controls_timer_.Reset();
}
