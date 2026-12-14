import ArdiaDesign
import SwiftUI

public nonisolated enum SpaceSwatch {
  public static let presets: [String: UInt32] = Dictionary(
    uniqueKeysWithValues: SpacePreset.allCases.map { ($0.rawValue, $0.swatch.hexValue) }
  )
  public static let fallback: UInt32 = SpacePreset.plum.swatch.hexValue

  public static func hex(for color: String?) -> UInt32 {
    guard let color else { return fallback }
    if color.hasPrefix("#"), let value = UInt32(color.dropFirst(), radix: 16), color.utf8.count == 7 { return value }
    return presets[color.lowercased()] ?? fallback
  }

  public static func color(for name: String?) -> Color {
    Color(systemHex: hex(for: name))
  }

  public struct Ink: Equatable, Sendable {
    public let fill: RGB
    public let label: RGB
  }

  public static let darkLabel = RGB(hex: 0x1C1C1E)
  public static let minimumContrast = 4.5

  public static func label(for name: String?) -> Color {
    RGBA(ink(for: name).label).color
  }

  public static func ink(for name: String?) -> Ink {
    let swatch = RGB(hex: hex(for: name))
    for step in 0...5 {
      let fill = swatch.mixed(with: .black, amount: Double(step) * 0.05)
      if fill.contrast(with: .white) >= minimumContrast { return Ink(fill: fill, label: .white) }
    }
    return Ink(fill: swatch, label: darkLabel)
  }
}
