#if os(iOS)
import CoreGraphics

@MainActor
enum PageMenuHeight {
  static var last: CGFloat?
  static var site: CGFloat?
}
#endif
