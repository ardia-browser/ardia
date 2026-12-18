import CoreGraphics

nonisolated public enum ToastTokens {
  public static let minHeight: CGFloat = 48
  public static let corner: CGFloat = minHeight / 2
  public static let leadingPadding: CGFloat = 16
  public static let trailingPadding: CGFloat = 18
  public static let actionTrailingPadding: CGFloat = 6
  public static let verticalPadding: CGFloat = 12
  public static let spacing: CGFloat = 8
  public static let actionSpacing: CGFloat = 4
  public static let actionPadding: CGFloat = 12
  public static let iconSize: CGFloat = 15
  public static let textSpacing: CGFloat = 1
  public static let detailOpacity = 0.72
  public static let barGap: CGFloat = 8
  public static let miniPlayerLift: CGFloat = 66
  public static let keyboardTopGap: CGFloat = 4
  public static let enterOffset: CGFloat = 24
  public static let enterScale: CGFloat = 0.92
  public static let exitDrop: CGFloat = 16
  public static let dismissDistance: CGFloat = 24
  public static let dismissProjection: CGFloat = 40
  public static let projectionFactor: CGFloat = 0.499
  public static let towardResistance: CGFloat = 0.25

  public static let plate = SchemeColor(light: RGBA(.white, alpha: 0.97), dark: RGBA(red: 38, green: 38, blue: 40, alpha: 0.97))
  public static let border = SchemeColor(light: RGBA(.black, alpha: 0.1), dark: RGBA(.white, alpha: 0.1))
  public static let shadow = SchemeColor(light: RGBA(.black, alpha: 0.14), dark: RGBA(.black, alpha: 0.5))
  public static let shadowRadius: CGFloat = 18
  public static let shadowY: CGFloat = 4
}
