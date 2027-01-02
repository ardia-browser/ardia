import CoreFoundation
import SwiftUI

public nonisolated enum ReadingDirection {
  public static func of(_ text: String) -> LayoutDirection? {
    var leftToRight = 0
    var rightToLeft = 0
    var nonASCII: [Unicode.Scalar: Int] = [:]
    accumulate(text, leftToRight: &leftToRight, rightToLeft: &rightToLeft, nonASCII: &nonASCII)
    return resolve(leftToRight: leftToRight, rightToLeft: rightToLeft, nonASCII: nonASCII)
  }

  public static func of(_ texts: [String]) -> LayoutDirection? {
    var leftToRight = 0
    var rightToLeft = 0
    var nonASCII: [Unicode.Scalar: Int] = [:]
    for text in texts { accumulate(text, leftToRight: &leftToRight, rightToLeft: &rightToLeft, nonASCII: &nonASCII) }
    return resolve(leftToRight: leftToRight, rightToLeft: rightToLeft, nonASCII: nonASCII)
  }

  private static func accumulate(_ text: String, leftToRight: inout Int, rightToLeft: inout Int, nonASCII: inout [Unicode.Scalar: Int]) {
    for scalar in text.unicodeScalars {
      if scalar.value <= 0x7F {
        if (0x41...0x5A).contains(scalar.value) || (0x61...0x7A).contains(scalar.value) { leftToRight += 1 }
        continue
      }
      if isLetter(scalar) { nonASCII[scalar, default: 0] += 1 }
    }
  }

  private static func isLetter(_ scalar: Unicode.Scalar) -> Bool {
    switch scalar.properties.generalCategory {
    case .uppercaseLetter, .lowercaseLetter, .titlecaseLetter, .modifierLetter, .otherLetter: true
    default: false
    }
  }

  private static func resolve(leftToRight: Int, rightToLeft: Int, nonASCII: [Unicode.Scalar: Int]) -> LayoutDirection? {
    var leftToRight = leftToRight
    var rightToLeft = rightToLeft
    if !nonASCII.isEmpty {
      var units: [UniChar] = []
      var entries: [(offset: Int, count: Int)] = []
      units.reserveCapacity(nonASCII.count * 3)
      entries.reserveCapacity(nonASCII.count)
      for (scalar, count) in nonASCII {
        entries.append((units.count, count))
        units.append(contentsOf: scalar.utf16)
        units.append(0x000A)
      }
      if let string = CFStringCreateWithCharacters(nil, units, units.count), let attributed = CFAttributedStringCreate(nil, string, nil) {
        let length = units.count
        var ltrLevels = [UInt8](repeating: 0, count: length)
        var ltrBase = [UInt8](repeating: 0, count: length)
        var rtlLevels = [UInt8](repeating: 0, count: length)
        var rtlBase = [UInt8](repeating: 0, count: length)
        let range = CFRange(location: 0, length: length)
        _ = CFAttributedStringGetBidiLevelsAndResolvedDirections(attributed, range, 0, &ltrLevels, &ltrBase)
        _ = CFAttributedStringGetBidiLevelsAndResolvedDirections(attributed, range, 1, &rtlLevels, &rtlBase)
        for entry in entries {
          let ltrOdd = (ltrLevels[entry.offset] & 1) == 1
          let rtlOdd = (rtlLevels[entry.offset] & 1) == 1
          if ltrOdd && rtlOdd { rightToLeft += entry.count }
          else if !ltrOdd && !rtlOdd { leftToRight += entry.count }
        }
      }
    }
    if leftToRight == 0 && rightToLeft == 0 { return nil }
    return rightToLeft >= leftToRight ? .rightToLeft : .leftToRight
  }
}

public struct InReadingDirection<Content: View>: View {
  @Environment(\.layoutDirection) private var fallback
  private let direction: LayoutDirection?
  private let content: Content

  public init(_ text: String, @ViewBuilder content: () -> Content) {
    self.direction = ReadingDirection.of(text)
    self.content = content()
  }

  public init(_ texts: [String], @ViewBuilder content: () -> Content) {
    self.direction = ReadingDirection.of(texts)
    self.content = content()
  }

  public var body: some View {
    content
      .environment(\.layoutDirection, direction ?? fallback)
      .multilineTextAlignment(.leading)
      .writingDirection(strategy: .layoutBased)
  }
}
