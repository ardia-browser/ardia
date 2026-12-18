import Foundation

nonisolated enum Punycode {
  private static let base = 36
  private static let tMin = 1
  private static let tMax = 26
  private static let skew = 38
  private static let damp = 700
  private static let initialBias = 72
  private static let initialN = 128

  static func decodeLabel(_ label: String) -> String {
    guard label.hasPrefix("xn--") else { return label }
    return decode(String(label.dropFirst(4))) ?? label
  }

  static func decode(_ input: String) -> String? {
    let scalars = Array(input.unicodeScalars)
    var output: [UnicodeScalar] = []
    var start = 0
    if let delimiter = scalars.lastIndex(of: "-") {
      guard scalars[..<delimiter].allSatisfy(\.isASCII) else { return nil }
      output = Array(scalars[..<delimiter])
      start = delimiter + 1
    }
    var n = initialN
    var i = 0
    var bias = initialBias
    var index = start
    while index < scalars.count {
      let oldI = i
      var w = 1
      var k = base
      while true {
        guard index < scalars.count, let digit = digit(scalars[index]) else { return nil }
        index += 1
        let (product, overflow) = digit.multipliedReportingOverflow(by: w)
        guard !overflow, i <= Int.max - product else { return nil }
        i += product
        let t = k <= bias ? tMin : (k >= bias + tMax ? tMax : k - bias)
        if digit < t { break }
        let (next, wOverflow) = w.multipliedReportingOverflow(by: base - t)
        guard !wOverflow else { return nil }
        w = next
        k += base
      }
      bias = adapt(delta: i - oldI, count: output.count + 1, first: oldI == 0)
      let (next, nOverflow) = n.addingReportingOverflow(i / (output.count + 1))
      guard !nOverflow else { return nil }
      n = next
      i %= output.count + 1
      guard let scalar = UnicodeScalar(n) else { return nil }
      output.insert(scalar, at: i)
      i += 1
    }
    return String(String.UnicodeScalarView(output))
  }

  private static func digit(_ scalar: UnicodeScalar) -> Int? {
    switch scalar.value {
    case 48...57: Int(scalar.value) - 22
    case 65...90: Int(scalar.value) - 65
    case 97...122: Int(scalar.value) - 97
    default: nil
    }
  }

  private static func adapt(delta: Int, count: Int, first: Bool) -> Int {
    var delta = first ? delta / damp : delta / 2
    delta += delta / count
    var k = 0
    while delta > ((base - tMin) * tMax) / 2 {
      delta /= base - tMin
      k += base
    }
    return k + (base - tMin + 1) * delta / (delta + skew)
  }
}
