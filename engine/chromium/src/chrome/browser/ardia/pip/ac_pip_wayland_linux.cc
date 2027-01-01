#include <algorithm>
#include <cmath>
#include <memory>
#include <optional>

#include "chrome/browser/ardia/pip/ac_pip_window.h"
#include "ui/base/cursor/cursor.h"
#include "ui/base/cursor/mojom/cursor_type.mojom-shared.h"
#include "ui/base/hit_test.h"
#include "ui/events/event.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/size.h"
#include "ui/ozone/public/ozone_platform.h"

namespace {

class WaylandPipWindow final : public ArdiaVideoOverlayWindow {
 public:
  using ArdiaVideoOverlayWindow::ArdiaVideoOverlayWindow;

  int GetNonClientComponent(const gfx::Point& point) override {
    if (drag_) {
      return HTCLIENT;
    }
    const int hit = ArdiaVideoOverlayWindow::GetNonClientComponent(point);
    if (ui::IsResizingComponent(hit) && AspectLimits()) {
      return HTCLIENT;
    }
    return hit;
  }

  void OnMouseEvent(ui::MouseEvent* event) override {
    if (!CanHandleInput()) {
      ArdiaVideoOverlayWindow::OnMouseEvent(event);
      return;
    }
    const auto type = event->type();
    if (drag_ && !drag_->touch) {
      if (type == ui::EventType::kMouseReleased) {
        event->SetHandled();
        if (event->changed_button_flags() & ui::EF_LEFT_MOUSE_BUTTON) {
          drag_.reset();
          ReleaseCapture();
        }
        return;
      }
      if (type == ui::EventType::kMouseDragged) {
        event->SetHandled();
        Resize(event->location());
        return;
      }
      if (type == ui::EventType::kMousePressed) {
        event->SetHandled();
        return;
      }
      if (type == ui::EventType::kMouseMoved && !event->IsLeftMouseButton()) {
        auto alive = GetWeakPtr();
        drag_.reset();
        ReleaseCapture();
        if (!alive) {
          return;
        }
      }
    }
    if (type == ui::EventType::kMousePressed &&
        event->IsOnlyLeftMouseButton() &&
        BeginResize(event->location(), false)) {
      event->SetHandled();
      auto alive = GetWeakPtr();
      SetCapture(nullptr);
      if (alive && !HasCapture()) {
        drag_.reset();
      }
      return;
    }
    if (!drag_ && (type == ui::EventType::kMouseMoved ||
                   type == ui::EventType::kMouseEntered)) {
      const int hit =
          ArdiaVideoOverlayWindow::GetNonClientComponent(event->location());
      const bool resizing = ui::IsResizingComponent(hit) && AspectLimits();
      auto alive = GetWeakPtr();
      ArdiaVideoOverlayWindow::OnMouseEvent(event);
      if (alive && resizing) {
        SetCursor(CursorForEdge(hit));
      }
      return;
    }
    ArdiaVideoOverlayWindow::OnMouseEvent(event);
  }

  void OnMouseCaptureLost() override {
    drag_.reset();
    ArdiaVideoOverlayWindow::OnMouseCaptureLost();
  }

  void OnGestureEvent(ui::GestureEvent* event) override {
    const auto type = event->type();
    if (type == ui::EventType::kGestureScrollBegin && CanHandleInput() &&
        BeginResize(event->location(), true)) {
      event->SetHandled();
      return;
    }
    if (drag_ && drag_->touch) {
      event->SetHandled();
      if (!CanHandleInput() || type == ui::EventType::kGestureScrollEnd ||
          type == ui::EventType::kScrollFlingStart ||
          type == ui::EventType::kGestureEnd) {
        drag_.reset();
      } else if (type == ui::EventType::kGestureScrollUpdate) {
        Resize(event->location());
      }
      return;
    }
    ArdiaVideoOverlayWindow::OnGestureEvent(event);
  }

 private:
  struct Drag {
    int edge;
    gfx::Point origin;
    gfx::Size size;
    bool touch;
  };

  struct Limits {
    gfx::Size video;
    gfx::Size minimum;
    gfx::Size maximum;
    double lower;
    double upper;
  };

  static int ClampDim(double value, int low, int high) {
    return static_cast<int>(std::round(
        std::clamp(value, static_cast<double>(low), static_cast<double>(high))));
  }

  static ui::mojom::CursorType CursorForEdge(int edge) {
    using Cursor = ui::mojom::CursorType;
    switch (edge) {
      case HTLEFT:
      case HTRIGHT:
        return Cursor::kEastWestResize;
      case HTTOP:
      case HTBOTTOM:
        return Cursor::kNorthSouthResize;
      case HTTOPLEFT:
      case HTBOTTOMRIGHT:
        return Cursor::kNorthWestSouthEastResize;
      default:
        return Cursor::kNorthEastSouthWestResize;
    }
  }

  std::optional<Limits> AspectLimits() {
    const gfx::Size video = GetNaturalSize();
    const gfx::Size minimum = GetMinimumSize();
    const gfx::Size maximum = GetMaximumSize();
    if (video.IsEmpty() || maximum.IsEmpty() ||
        minimum.width() > maximum.width() ||
        minimum.height() > maximum.height()) {
      return std::nullopt;
    }
    const double width = video.width();
    const double height = video.height();
    const double lower =
        std::max(minimum.width() / width, minimum.height() / height);
    const double upper =
        std::min(maximum.width() / width, maximum.height() / height);
    if (lower > upper) {
      return std::nullopt;
    }
    return Limits{video, minimum, maximum, lower, upper};
  }

  bool BeginResize(const gfx::Point& point, bool touch) {
    if (drag_ || !AspectLimits()) {
      return false;
    }
    const int hit = ArdiaVideoOverlayWindow::GetNonClientComponent(point);
    if (!ui::IsResizingComponent(hit)) {
      return false;
    }
    drag_ = Drag{hit, point, GetWindowBoundsInScreen().size(), touch};
    return true;
  }

  void Resize(const gfx::Point& point) {
    const int edge = drag_->edge;
    const bool left =
        edge == HTLEFT || edge == HTTOPLEFT || edge == HTBOTTOMLEFT;
    const bool top = edge == HTTOP || edge == HTTOPLEFT || edge == HTTOPRIGHT;
    const double dx = static_cast<double>(point.x()) - drag_->origin.x();
    const double dy = static_cast<double>(point.y()) - drag_->origin.y();
    const double target_width = drag_->size.width() + (left ? -dx : dx);
    const double target_height = drag_->size.height() + (top ? -dy : dy);
    gfx::Size size;
    if (const auto limits = AspectLimits()) {
      const double width = limits->video.width();
      const double height = limits->video.height();
      double scale;
      if (edge == HTLEFT || edge == HTRIGHT) {
        scale = target_width / width;
      } else if (edge == HTTOP || edge == HTBOTTOM) {
        scale = target_height / height;
      } else {
        scale = (target_width * width + target_height * height) /
                (width * width + height * height);
      }
      const double longest = std::max(width, height);
      const double fitted =
          std::round(std::clamp(scale, limits->lower, limits->upper) *
                     longest) /
          longest;
      size = gfx::Size(
          ClampDim(width * fitted, limits->minimum.width(),
                   limits->maximum.width()),
          ClampDim(height * fitted, limits->minimum.height(),
                   limits->maximum.height()));
    } else {
      const gfx::Size minimum = GetMinimumSize();
      const gfx::Size maximum = GetMaximumSize();
      if (maximum.IsEmpty() || minimum.width() > maximum.width() ||
          minimum.height() > maximum.height()) {
        return;
      }
      const bool horizontal = edge != HTTOP && edge != HTBOTTOM;
      const bool vertical = edge != HTLEFT && edge != HTRIGHT;
      size = gfx::Size(
          horizontal
              ? ClampDim(target_width, minimum.width(), maximum.width())
              : ClampDim(drag_->size.width(), minimum.width(), maximum.width()),
          vertical
              ? ClampDim(target_height, minimum.height(), maximum.height())
              : ClampDim(drag_->size.height(), minimum.height(),
                         maximum.height()));
    }
    if (size != GetWindowBoundsInScreen().size()) {
      SetSize(size);
    }
  }

  std::optional<Drag> drag_;
};

}

std::unique_ptr<VideoOverlayWindowViews> NewArdiaVideoOverlayWindow(
    content::VideoPictureInPictureWindowController* controller) {
  if (ui::OzonePlatform::GetInstance()
          ->GetPlatformProperties()
          .supports_global_screen_coordinates) {
    return std::make_unique<ArdiaVideoOverlayWindow>(controller);
  }
  return std::make_unique<WaylandPipWindow>(controller);
}
