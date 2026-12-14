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

  public static func labelIsDark(for name: String?) -> Bool {
    RGB(hex: hex(for: name)).contrast(with: RGB(hex: 0xFFFFFF)) < 3
  }

  public static func label(for name: String?) -> Color {
    labelIsDark(for: name) ? Color(systemHex: 0x1C1C1E) : .white
  }
}
