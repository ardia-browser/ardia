import CoreGraphics
import Testing
@testable import ArdiaWeb

@Suite struct FullPageSpotTests {
  private let screen = CGSize(width: 400, height: 800)
  private let content = CGSize(width: 400, height: 5000)
  private let sheet = CGRect(x: 0, y: 0, width: 400, height: 5000)

  private func spot(at y: CGFloat, of content: CGSize? = nil, in pages: [CGRect]) -> FullPageSpot? {
    FullPageSpot(showing: CGRect(origin: CGPoint(x: 0, y: y), size: screen), of: content ?? self.content, in: pages)
  }

  @Test func `the part on screen is measured from the bottom of the PDF`() throws {
    let spot = try #require(spot(at: 1000, in: [sheet]))
    #expect(spot.page == 0)
    #expect(spot.rect == CGRect(x: 0, y: 3200, width: 400, height: 800))
  }

  @Test func `space above the top and past the end is left out`() {
    #expect(spot(at: -60, in: [sheet])?.rect == CGRect(x: 0, y: 4260, width: 400, height: 740))
    #expect(spot(at: 4300, in: [sheet])?.rect == CGRect(x: 0, y: 0, width: 400, height: 700))
  }

  @Test func `a zoomed page is scaled back to the PDF`() {
    let spot = spot(at: 2000, of: CGSize(width: 800, height: 10000), in: [sheet])
    #expect(spot?.rect == CGRect(x: 0, y: 3600, width: 200, height: 400))
  }

  @Test func `a later sheet is found and the part stays on it`() {
    let sheets = [CGRect(x: 0, y: 0, width: 400, height: 3000), CGRect(x: 0, y: 0, width: 400, height: 2000)]
    #expect(spot(at: 3500, in: sheets)?.page == 1)
    #expect(spot(at: 3500, in: sheets)?.rect == CGRect(x: 0, y: 700, width: 400, height: 800))
    #expect(spot(at: 2600, in: sheets)?.rect == CGRect(x: 0, y: 0, width: 400, height: 400))
  }

  @Test func `just before a sheet ends, the next one holds the part`() {
    let sheets = [CGRect(x: 0, y: 0, width: 400, height: 3000), CGRect(x: 0, y: 0, width: 400, height: 2000)]
    #expect(spot(at: 2900, in: sheets)?.page == 1)
    #expect(spot(at: 2900, in: sheets)?.rect == CGRect(x: 0, y: 1300, width: 400, height: 700))
  }

  @Test func `a page that grew past its PDF has no answer`() {
    #expect(spot(at: 7000, of: CGSize(width: 400, height: 8000), in: [sheet]) == nil)
    #expect(spot(at: 0, in: []) == nil)
  }
}
