#pragma once
#include "base/time/time.h"
namespace media_session {
class MediaPosition {
 public:
  MediaPosition() = default;
  MediaPosition(double rate, base::TimeDelta duration, base::TimeDelta position,
                base::TimeTicks updated_at = base::TimeTicks::Now())
      : rate_(rate), duration_(duration), position_(position), updated_at_(updated_at) {}
  base::TimeDelta GetPositionAtTime(base::TimeTicks now) const {
    const double dt = now.s - updated_at_.s;
    double pos = position_.s + dt * rate_;
    if (pos < 0.0) pos = 0.0;
    if (!duration_.is_max() && duration_.s > 0.0 && pos > duration_.s) pos = duration_.s;
    return base::Seconds(pos);
  }
  base::TimeDelta duration() const { return duration_; }
  double playback_rate() const { return rate_; }
 private:
  double rate_ = 1.0;
  base::TimeDelta duration_;
  base::TimeDelta position_;
  base::TimeTicks updated_at_;
};
}
