import ArdiaDesign
import ArdiaWeb
import CoreFoundation
import CoreGraphics
import SwiftUI
import Testing
@testable import ArdiaBrowsing

@Suite struct ReaderReadingDirectionTests {
  private let hebrew = "שלום לכולם"
  private let hebrewAfterEnglish = "iPhone טלפון חכם"
  private let arabic = "مرحبا بالجميع"
  private let english = "Hello everyone"
  private let width: CGFloat = 360

  private struct Band {
    let minX: Int
    let maxX: Int
  }

  @MainActor
  private func bands(for article: ReaderArticle, phone: LayoutDirection = .leftToRight) throws -> [Band] {
    let view = ReaderArticleView(article: article, preferences: ReaderPreferences(), ink: .black)
      .frame(width: width, alignment: .leading)
      .padding(8)
      .background(.white)
      .environment(\.layoutDirection, phone)
    let renderer = ImageRenderer(content: view)
    renderer.scale = 1
    let image = try #require(renderer.cgImage)
    let w = image.width
    let h = image.height
    let bpr = image.bytesPerRow
    let data = try #require(image.dataProvider?.data)
    let ptr = try #require(CFDataGetBytePtr(data))
    var found: [Band] = []
    var inBand = false
    var curMin = w
    var curMax = -1
    var gap = 0
    for y in 0..<h {
      var rowMin = w
      var rowMax = -1
      for x in 0..<w {
        let offset = y * bpr + x * 4
        if ptr[offset + 3] > 128 && (ptr[offset] < 220 || ptr[offset + 1] < 220 || ptr[offset + 2] < 220) {
          if x < rowMin { rowMin = x }
          if x > rowMax { rowMax = x }
        }
      }
      if rowMax >= 0 {
        inBand = true
        gap = 0
        if rowMin < curMin { curMin = rowMin }
        if rowMax > curMax { curMax = rowMax }
      } else if inBand {
        gap += 1
        if gap >= 6 {
          found.append(Band(minX: curMin, maxX: curMax))
          inBand = false
          curMin = w
          curMax = -1
          gap = 0
        }
      }
    }
    if inBand {
      found.append(Band(minX: curMin, maxX: curMax))
    }
    return found
  }

  private func expectRight(_ band: Band) {
    #expect(band.maxX > Int(width) - 20)
    #expect(band.minX > 120)
  }

  private func expectLeft(_ band: Band) {
    #expect(band.minX < 40)
    #expect(band.maxX < Int(width) - 80)
  }

  @Test @MainActor func `a right to left article starts on the right`() throws {
    let article = ReaderArticle(
      title: "חדשות היום",
      byline: "",
      site: "News",
      leadImage: nil,
      blocks: [
        .heading(hebrew, level: 2),
        .paragraph(hebrewAfterEnglish),
        .quote(arabic),
        .listItem(hebrew, ordered: false),
        .paragraph("2027"),
        .code("let x = 1"),
      ]
    )
    let rows = try bands(for: article, phone: .leftToRight)
    #expect(rows.count == 8)
    for row in rows {
      expectRight(row)
    }
  }

  @Test @MainActor func `an english article stays on the left whatever the phones language`() throws {
    let article = ReaderArticle(
      title: "Today",
      byline: "",
      site: "News",
      leadImage: nil,
      blocks: [
        .paragraph(english),
        .paragraph("\(english) again"),
      ]
    )
    for phone in [LayoutDirection.leftToRight, .rightToLeft] {
      let rows = try bands(for: article, phone: phone)
      #expect(rows.count == 5)
      for row in rows {
        expectLeft(row)
      }
    }
  }

  @Test @MainActor func `each paragraph of a mixed article keeps its own side`() throws {
    let article = ReaderArticle(
      title: "Today",
      byline: "",
      site: "News",
      leadImage: nil,
      blocks: [
        .paragraph(english),
        .paragraph(hebrew),
        .paragraph("\(english) again"),
      ]
    )
    let rows = try bands(for: article, phone: .leftToRight)
    #expect(rows.count == 6)
    expectLeft(rows[3])
    expectRight(rows[4])
    expectLeft(rows[5])
  }
}
