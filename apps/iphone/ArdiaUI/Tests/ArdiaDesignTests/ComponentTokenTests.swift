import CoreGraphics
import SwiftUI
import Testing
@testable import ArdiaDesign

struct ComponentTokenTests {
  @Test func `monogram host, letter and tint follow the reference`() {
    #expect(Monogram.host(of: "https://www.GitHub.com/ardia") == "github.com")
    #expect(Monogram.host(of: "https://user:pw@Example.org:8080/x") == "example.org")
    #expect(Monogram.host(of: "http://[::1]:80/") == "[::1]")
    #expect(Monogram.host(of: "not a url") == nil)
    #expect(Monogram.host(of: nil) == nil)
    #expect(Monogram.letter(of: "github.com") == "G")
    #expect(Monogram.letter(of: "-.-") == nil)
    #expect(Monogram.hash("a") == 177_670)
    #expect(Monogram.tint(of: nil) == RGB(hex: 0x8E8E93))
    #expect(Monogram(pageURL: "https://github.com").colors.count == 2)
  }

  @Test(arguments: PressKind.allCases)
  func `releasing restores every press style`(kind: PressKind) {
    let rest = kind.visual(pressed: false, reduceMotion: false)
    #expect(rest.opacity == 1 && rest.scale == 1 && rest.brightness == 0 && !rest.highlightsRow)
  }

  @Test func `pressed visuals match the spec`() {
    #expect(PressKind.text.visual(pressed: true, reduceMotion: false).opacity == 0.3)
    #expect(PressKind.text.visual(pressed: true, reduceMotion: false).scale == 1)
    #expect(PressKind.icon.visual(pressed: true, reduceMotion: false).scale == 0.93)
    #expect(PressKind.icon.visual(pressed: true, reduceMotion: false).opacity == 0.35)
    #expect(PressKind.glyphOnGlass.visual(pressed: true, reduceMotion: false).scale == 0.94)
    let filled = PressKind.filled.visual(pressed: true, reduceMotion: false)
    #expect(filled.scale == 0.97 && filled.opacity == 1 && filled.brightness < 0)
    #expect(PressKind.row.visual(pressed: true, reduceMotion: false).highlightsRow)
  }

  @Test(arguments: PressKind.allCases)
  func `reduce motion never scales`(kind: PressKind) {
    #expect(kind.visual(pressed: true, reduceMotion: true).scale == 1)
  }

  @Test func `springs match the reference stiffness formula`() {
    let settle = Motion.settle
    #expect(abs(settle.stiffness - pow(2 * .pi / 0.26, 2)) < 1e-9)
    #expect(abs(settle.dampingCoefficient - 2 * settle.stiffness.squareRoot()) < 1e-9)
    #expect(Motion.deckEnter.bounce.map { abs($0 - 0.12) < 1e-9 } == true)
    #expect(SpringToken(response: 1, damping: 1.2).bounce == nil)
    #expect(Motion.relativeVelocity(300, over: 0) == 0)
    #expect(Motion.relativeVelocity(9000, over: 10) == 30)
  }

  @Test func `fixed fonts cap at 1.35`() {
    #expect(FixedFont.barHost.scaledSize(fontScale: 1) == 15)
    #expect(FixedFont.barHost.scaledSize(fontScale: 3) == 20.25)
    #expect(FixedFont.searchField.scaledSize(fontScale: 1.2) == 24)
    #expect(abs(SettingsIconTile.side(base: 29, scale: 3) - 46.4) < 1e-9)
    #expect(Typography.fontScale(for: .large) == 1)
    #expect(Typography.style(forReferenceSize: 13) == .footnote)
    #expect(Typography.style(forReferenceSize: 14) == nil)
  }

  @Test func `haptic rate limits are 35 ms for detents and 80 ms for the rest`() {
    var limiter = HapticRateLimiter()
    let start = ContinuousClock.now
    let results = [
      limiter.admit(.detent, at: start),
      limiter.admit(.detent, at: start + .milliseconds(34)),
      limiter.admit(.detent, at: start + .milliseconds(35)),
      limiter.admit(.land, at: start),
      limiter.admit(.land, at: start + .milliseconds(79)),
      limiter.admit(.land, at: start + .milliseconds(80)),
    ]
    #expect(results == [true, false, true, true, false, true])
  }

  @Test func `haptics service plays, limits and honors the switch`() {
    var now = ContinuousClock.now
    let haptics = Haptics(now: { now }, recordsPlayed: true)
    #expect(haptics.play(.success))
    #expect(!haptics.play(.success))
    now += .milliseconds(100)
    haptics.isEnabled = false
    #expect(!haptics.play(.success))
    haptics.isEnabled = true
    #expect(haptics.play(.success))
    #expect(haptics.played == [.success, .success])
  }

  @Test func `deck transition pose interpolates frame, corner and scale`() {
    let pose = DeckTransitionPose(pageFrame: CGRect(x: 0, y: 0, width: 400, height: 800), cardFrame: CGRect(x: 100, y: 200, width: 200, height: 400), pageCorner: 62, cardCorner: 20)
    #expect(pose.frame(at: 0) == pose.pageFrame)
    #expect(pose.frame(at: 1) == pose.cardFrame)
    #expect(pose.frame(at: 0.5) == CGRect(x: 50, y: 100, width: 300, height: 600))
    #expect(pose.corner(at: 0.5) == 41)
    #expect(pose.scale(at: 1) == 0.5)
    #expect(pose.frame(at: .nan) == pose.pageFrame)
    #expect(pose.corner(at: 10) == 0)
  }

  @Test func `search anchor ids match the reference morph ids`() {
    #expect(SearchAnchorID.allCases.map(\.rawValue) == ["searchStageAnchor", "searchStagePlus", "searchStageStartPlus", "searchStageDeckPlus"])
    #expect(SearchAnchorID.deckPlus.faceID == "searchStageDeckPlusFace")
  }

  @Test func `glass clarity maps to two choices`() {
    #expect(GlassClarity.allCases.map(\.title) == ["Frosted", "Clear"])
  }
}
