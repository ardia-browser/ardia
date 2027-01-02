import ArdiaDesign
import CoreFoundation
import CoreGraphics
import SwiftUI
import Testing

@Suite struct ReadingDirectionTests {
  private let hebrew = "שלום לכולם"
  private let hebrewAfterEnglish = "iPhone טלפון חכם"
  private let arabic = "مرحبا بالجميع"
  private let persian = "سلام دنیا"
  private let urdu = "سلام دنیا پاکستان"
  private let english = "Hello everyone"

  @Test func `the script most of the text uses decides`() {
    #expect(ReadingDirection.of(hebrew) == .rightToLeft)
    #expect(ReadingDirection.of(arabic) == .rightToLeft)
    #expect(ReadingDirection.of(persian) == .rightToLeft)
    #expect(ReadingDirection.of(urdu) == .rightToLeft)
    #expect(ReadingDirection.of("\u{1E900}\u{1E901}\u{1E902}") == .rightToLeft)
    #expect(ReadingDirection.of(hebrewAfterEnglish) == .rightToLeft)
    #expect(ReadingDirection.of(english) == .leftToRight)
    #expect(ReadingDirection.of("\(english), or שלום") == .leftToRight)
    #expect(ReadingDirection.of([english, hebrew, arabic]) == .rightToLeft)
    #expect(ReadingDirection.of("ab של") == .rightToLeft)
    #expect(ReadingDirection.of("\(hebrew) १२३४५") == .rightToLeft)
    #expect(ReadingDirection.of("\(hebrew) \u{200E}\u{200E}\u{200E}\u{200E}\u{200E}\u{200E}\u{200E}\u{200E}\u{200E}\u{200E}") == .rightToLeft)
    #expect(ReadingDirection.of("\(english) \u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}\u{200F}") == .leftToRight)
    #expect(ReadingDirection.of(["१२३४५", "\u{200E}\u{200F}"]) == nil)
    #expect(ReadingDirection.of(["2027 – 50%", ""]) == nil)
    #expect(ReadingDirection.of(["\u{02C6}\u{02C7}"]) == nil)
    #expect(ReadingDirection.of([]) == nil)
  }

  @MainActor
  private func render(_ view: some View) throws -> CGImage {
    let renderer = ImageRenderer(content: view)
    renderer.scale = 1
    return try #require(renderer.cgImage)
  }

  private func darkBounds(in image: CGImage) -> (minX: Int, maxX: Int, leftMass: Int, rightMass: Int) {
    let width = image.width
    let height = image.height
    let bytesPerRow = image.bytesPerRow
    guard let data = image.dataProvider?.data, let ptr = CFDataGetBytePtr(data) else {
      return (width, -1, 0, 0)
    }
    var minX = width
    var maxX = -1
    for y in 0..<height {
      for x in 0..<width {
        let offset = y * bytesPerRow + x * 4
        if ptr[offset] < 200 || ptr[offset + 1] < 200 || ptr[offset + 2] < 200 {
          if x < minX { minX = x }
          if x > maxX { maxX = x }
        }
      }
    }
    guard maxX >= minX else { return (width, -1, 0, 0) }
    let mid = (minX + maxX) / 2
    var leftMass = 0
    var rightMass = 0
    for y in 0..<height {
      for x in minX...maxX {
        let offset = y * bytesPerRow + x * 4
        if ptr[offset] < 200 || ptr[offset + 1] < 200 || ptr[offset + 2] < 200 {
          if x < mid { leftMass += 1 } else { rightMass += 1 }
        }
      }
    }
    return (minX, maxX, leftMass, rightMass)
  }

  @Test @MainActor func `each wrapped line starts on its own side`() throws {
    let width: CGFloat = 320
    for text in [hebrew, arabic, hebrewAfterEnglish] {
      let image = try render(
        InReadingDirection(text) {
          Text(text)
            .font(.system(size: 18))
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .environment(\.layoutDirection, .leftToRight)
        .frame(width: width, height: 40)
        .background(.white)
        .foregroundStyle(.black)
      )
      let bounds = darkBounds(in: image)
      #expect(bounds.maxX > Int(width) - 20)
      #expect(bounds.minX > 100)
    }
    let ltrImage = try render(
      InReadingDirection(english) {
        Text(english)
          .font(.system(size: 18))
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      .environment(\.layoutDirection, .rightToLeft)
      .frame(width: width, height: 40)
      .background(.white)
      .foregroundStyle(.black)
    )
    let ltrBounds = darkBounds(in: ltrImage)
    #expect(ltrBounds.minX < 20)
    #expect(ltrBounds.maxX < Int(width) - 100)
  }

  @Test @MainActor func `mixed RTL text keeps RTL base writing direction`() throws {
    let mixed = "WWWW שלום"
    let image = try render(
      InReadingDirection(mixed) {
        Text(mixed)
          .font(.system(size: 20))
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      .environment(\.layoutDirection, .leftToRight)
      .frame(width: 260, height: 40)
      .background(.white)
      .foregroundStyle(.black)
    )
    let bounds = darkBounds(in: image)
    #expect(bounds.rightMass > bounds.leftMass)
  }

  @Test @MainActor func `digits only text falls back to the outer layout direction`() throws {
    let digits = "2027"
    for (outer, expectRight) in [(LayoutDirection.leftToRight, false), (LayoutDirection.rightToLeft, true)] {
      let image = try render(
        InReadingDirection(digits) {
          Text(digits)
            .font(.system(size: 18))
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .environment(\.layoutDirection, outer)
        .frame(width: 300, height: 40)
        .background(.white)
        .foregroundStyle(.black)
      )
      let bounds = darkBounds(in: image)
      if expectRight {
        #expect(bounds.maxX > 280)
        #expect(bounds.minX > 150)
      } else {
        #expect(bounds.minX < 20)
        #expect(bounds.maxX < 150)
      }
    }
  }

  @Test @MainActor func `bullet row puts the bullet on the reading start edge`() throws {
    func rowImage(_ text: String) throws -> CGImage {
      try render(
        InReadingDirection(text) {
          HStack(alignment: .firstTextBaseline, spacing: Spacing.tight) {
            Text(verbatim: "•")
            Text(text)
              .frame(maxWidth: .infinity, alignment: .leading)
          }
          .frame(maxWidth: .infinity, alignment: .leading)
        }
        .font(.system(size: 18))
        .environment(\.layoutDirection, .leftToRight)
        .frame(width: 320, height: 40)
        .background(.white)
        .foregroundStyle(.black)
      )
    }
    let arabicBounds = darkBounds(in: try rowImage(arabic))
    #expect(arabicBounds.maxX > 300)
    #expect(arabicBounds.minX > 100)
    let englishBounds = darkBounds(in: try rowImage(english))
    #expect(englishBounds.minX < 20)
    #expect(englishBounds.maxX < 220)
  }
}
