import ArdiaDesign
import SwiftUI

nonisolated enum SearchMorph {
  static let glyphFadeEnd = 0.45
  static let contentFadeStart = 0.3
  static let contentFadeEnd = 0.85
  static let glyphShrink = 0.72
  static let companionStart = 0.55
  static let companionFoldEnd = 0.15
  static let tintFadeEnd = 0.6
  static let travel = Motion.snap
  static let keyboardFallback: Duration = .milliseconds(300)

  static func reselectsOnLanding(landed: Bool, editsPage: Bool, opened: String, typed: String) -> Bool {
    landed && editsPage && !opened.isEmpty && typed == opened
  }

  static func ramp(_ progress: Double, from start: Double, to end: Double) -> Double {
    guard end > start else { return progress >= end ? 1 : 0 }
    let t = min(max((progress - start) / (end - start), 0), 1)
    return t * t * (3 - 2 * t)
  }

  static func glyphOpacity(_ progress: Double) -> Double {
    1 - ramp(progress, from: 0, to: glyphFadeEnd)
  }

  static func glyphScale(_ progress: Double) -> Double {
    1 - (1 - glyphShrink) * ramp(progress, from: 0, to: glyphFadeEnd)
  }

  static func contentOpacity(_ progress: Double) -> Double {
    ramp(progress, from: contentFadeStart, to: contentFadeEnd)
  }

  static func companionOpacity(_ progress: Double) -> Double {
    ramp(progress, from: companionStart, to: 1)
  }

  static func anchorTint(_ progress: Double) -> Double {
    1 - ramp(progress, from: 0, to: tintFadeEnd)
  }

  static func glyphLeading(_ progress: Double, capsuleWidth: CGFloat, glyphWidth: CGFloat?, rest: CGFloat?, landing: CGFloat) -> CGFloat {
    let start = rest ?? max((capsuleWidth - (glyphWidth ?? 0)) / 2, 0)
    let travel = ramp(progress, from: 0, to: glyphFadeEnd)
    return start + (landing - start) * travel
  }
}

struct MorphingField<Content: View, Glyph: View>: View, Animatable {
  var progress: CGFloat
  var lead: CGRect
  var field: CGRect
  let glyphWidth: CGFloat?
  let glyphRest: CGFloat?
  let insidePanel: Bool
  let glass: (Double) -> Glass
  let content: Content
  let glyph: Glyph
  @Environment(\.glassClarity) private var clarity

  var animatableData: AnimatablePair<CGFloat, AnimatablePair<CGRect.AnimatableData, CGRect.AnimatableData>> {
    get { AnimatablePair(progress, AnimatablePair(lead.animatableData, field.animatableData)) }
    set {
      progress = newValue.first
      lead.animatableData = newValue.second.first
      field.animatableData = newValue.second.second
    }
  }

  var body: some View {
    let frame = SearchGeometry.morphFrame(from: lead, to: field, progress: progress)
    let p = Double(progress)
    let filled = insidePanel ? SearchMorph.companionOpacity(p) : 0
    content
      .frame(width: field.width, height: field.height)
      .opacity(SearchMorph.contentOpacity(p))
      .frame(width: frame.width, height: frame.height, alignment: .leading)
      .overlay(alignment: .leading) {
        glyph
          .frame(width: glyphWidth)
          .scaleEffect(SearchMorph.glyphScale(p))
          .opacity(SearchMorph.glyphOpacity(p))
          .padding(.leading, SearchMorph.glyphLeading(
            p,
            capsuleWidth: frame.width,
            glyphWidth: glyphWidth,
            rest: glyphRest,
            landing: SearchGeometry.glyphLanding
          ))
          .allowsHitTesting(false)
          .accessibilityHidden(true)
      }
      .clipShape(.capsule)
      .contentShape(.capsule)
      .background {
        Capsule().fill(.fill.secondary).opacity(filled)
      }
      .background {
        Capsule().fill(.clear).clarityGlass(glass(p), clarity: clarity, in: .capsule).opacity(1 - filled)
      }
      .position(x: frame.midX, y: frame.midY)
  }
}

struct MorphOpacity: ViewModifier, Animatable {
  var progress: CGFloat
  let from: Double
  let to: Double

  var animatableData: CGFloat {
    get { progress }
    set { progress = newValue }
  }

  func body(content: Content) -> some View {
    content.opacity(SearchMorph.ramp(Double(progress), from: from, to: to))
  }
}
