import ArdiaDesign
import CoreFoundation
import CoreGraphics
import Foundation
import SwiftUI
import Testing
@testable import ArdiaIntegration

@Suite struct PageSummarySnippetDirectionTests {
  @Test @MainActor func `hebrew title and bullet align right while english bullet aligns left`() throws {
    let width: CGFloat = 340
    let view = PageSummarySnippet(
      title: "שלום לכולם",
      url: URL(string: "https://example.com/post"),
      lines: ["שלום לכולם", "Hello everyone"],
      openTab: nil
    )
    .frame(width: width)
    .background(.white)
    .foregroundStyle(.black)
    .environment(\.layoutDirection, .leftToRight)
    let renderer = ImageRenderer(content: view)
    renderer.scale = 1
    let image = try #require(renderer.cgImage)
    let w = image.width
    let h = image.height
    let bpr = image.bytesPerRow
    let data = try #require(image.dataProvider?.data)
    let ptr = try #require(CFDataGetBytePtr(data))
    var bands: [(minX: Int, maxX: Int)] = []
    var inBand = false
    var curMin = w
    var curMax = -1
    var gap = 0
    for y in 0..<h {
      var rowMin = w
      var rowMax = -1
      for x in 0..<w {
        let offset = y * bpr + x * 4
        if ptr[offset + 3] > 128 && (ptr[offset] < 200 || ptr[offset + 1] < 200 || ptr[offset + 2] < 200) {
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
          bands.append((curMin, curMax))
          inBand = false
          curMin = w
          curMax = -1
          gap = 0
        }
      }
    }
    if inBand {
      bands.append((curMin, curMax))
    }
    try #require(bands.count == 3)
    let titleBand = bands[0]
    let hebrewBullet = bands[1]
    let englishBullet = bands[2]
    #expect(titleBand.maxX > Int(width) - 30)
    #expect(hebrewBullet.maxX > Int(width) - 30)
    #expect(hebrewBullet.minX > 120)
    #expect(englishBullet.minX < 40)
    #expect(englishBullet.maxX < Int(width) - 100)
  }
}
