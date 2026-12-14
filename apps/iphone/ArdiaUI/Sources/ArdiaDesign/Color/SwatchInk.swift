nonisolated public struct SwatchInk: Equatable, Sendable {
  public static let darkLabel = RGB(hex: 0x1C1C1E)
  public static let minimumContrast = 4.5

  public let fill: RGB
  public let label: RGB

  public init(swatch hex: UInt32) {
    let swatch = RGB(hex: hex)
    for step in 0...5 {
      let fill = swatch.mixed(with: .black, amount: Double(step) * 0.05)
      if fill.contrast(with: .white) >= Self.minimumContrast {
        self.fill = fill
        self.label = .white
        return
      }
    }
    fill = swatch
    label = Self.darkLabel
  }
}
