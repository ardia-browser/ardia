#pragma once
namespace blink {
inline double ZoomLevelToZoomFactor(double z) { return 1.0 + z; }
inline double ZoomFactorToZoomLevel(double f) { return f; }
}
