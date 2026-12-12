import SwiftUI

public enum PressKind: String, CaseIterable, Sendable {
  case text
  case icon
  case glyphOnGlass
  case filled
  case row

  public struct Visual: Equatable, Sendable {
    public let opacity: Double
    public let scale: CGFloat
    public let brightness: Double
    public let highlightsRow: Bool
  }

  public func visual(pressed: Bool, reduceMotion: Bool) -> Visual {
    guard pressed else { return Visual(opacity: 1, scale: 1, brightness: 0, highlightsRow: false) }
    let visual: Visual =
      switch self {
      case .text: Visual(opacity: 0.3, scale: 1, brightness: 0, highlightsRow: false)
      case .icon: Visual(opacity: 0.35, scale: 0.93, brightness: 0, highlightsRow: false)
      case .glyphOnGlass: Visual(opacity: 1, scale: 0.94, brightness: 0, highlightsRow: false)
      case .filled: Visual(opacity: 1, scale: 0.97, brightness: -0.08, highlightsRow: false)
      case .row: Visual(opacity: 1, scale: 1, brightness: 0, highlightsRow: true)
      }
    guard reduceMotion else { return visual }
    return Visual(opacity: visual.opacity, scale: 1, brightness: visual.brightness, highlightsRow: visual.highlightsRow)
  }
}

public struct ArdiaPressStyle: ButtonStyle {
  let kind: PressKind

  public init(_ kind: PressKind) {
    self.kind = kind
  }

  public func makeBody(configuration: Configuration) -> some View {
    PressBody(kind: kind, label: configuration.label, isPressed: configuration.isPressed)
  }
}

private struct PressBody<Label: View>: View {
  let kind: PressKind
  let label: Label
  let isPressed: Bool

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var shownPressed = false
  @State private var pressedAt: ContinuousClock.Instant?

  var body: some View {
    let visual = kind.visual(pressed: shownPressed, reduceMotion: reduceMotion)
    label
      .opacity(visual.opacity)
      .scaleEffect(visual.scale)
      .brightness(visual.brightness)
      .background {
        if kind == .row {
          Rectangle()
            .fill(Color.primary.opacity(visual.highlightsRow ? 0.12 : 0))
        }
      }
      .contentShape(.rect)
      .onChange(of: isPressed, initial: true) { _, pressed in
        if pressed {
          pressedAt = .now
          withAnimation(PressTiming.down.animation) { shownPressed = true }
        } else {
          release()
        }
      }
  }

  private func release() {
    let held = pressedAt.map { ContinuousClock.now - $0 } ?? PressTiming.minimumHold
    let wait = PressTiming.minimumHold - held
    guard wait > .zero else {
      withAnimation(PressTiming.up.animation) { shownPressed = false }
      return
    }
    Task {
      try? await Task.sleep(for: wait)
      guard !isPressed else { return }
      withAnimation(PressTiming.up.animation) { shownPressed = false }
    }
  }
}

extension ButtonStyle where Self == ArdiaPressStyle {
  public static var ardiaText: ArdiaPressStyle { ArdiaPressStyle(.text) }
  public static var ardiaIcon: ArdiaPressStyle { ArdiaPressStyle(.icon) }
  public static var ardiaGlyphOnGlass: ArdiaPressStyle { ArdiaPressStyle(.glyphOnGlass) }
  public static var ardiaFilled: ArdiaPressStyle { ArdiaPressStyle(.filled) }
  public static var ardiaRow: ArdiaPressStyle { ArdiaPressStyle(.row) }
}

#Preview("Text") {
  Button("Edit") {}
    .buttonStyle(.ardiaText)
    .padding()
}

#Preview("Icon") {
  Button("Share", systemImage: "square.and.arrow.up") {}
    .labelStyle(.iconOnly)
    .font(.title2)
    .frame(width: HitTarget.minimum, height: HitTarget.minimum)
    .buttonStyle(.ardiaIcon)
    .padding()
}

#Preview("Glyph on Glass") {
  Button("New Tab", systemImage: "plus") {}
    .labelStyle(.iconOnly)
    .font(.system(size: 18, weight: .medium))
    .frame(width: BarInsets.control, height: BarInsets.control)
    .buttonStyle(.ardiaGlyphOnGlass)
    .glassEffect(.regular.interactive(), in: .circle)
    .padding()
    .background(SpaceGradient(look: .defaultLook, incognito: false, dark: false))
}

#Preview("Filled") {
  Button {} label: {
    Text("Continue")
      .font(.body.weight(.semibold))
      .foregroundStyle(.white)
      .frame(maxWidth: .infinity, minHeight: 50)
      .background(ColorRoles.formAccent.color, in: .rect(cornerRadius: Radius.control, style: .continuous))
  }
  .buttonStyle(.ardiaFilled)
  .padding()
}

#Preview("Row") {
  VStack(spacing: 0) {
    Button {} label: {
      Label("History", systemImage: "clock")
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .padding(.horizontal, Spacing.page)
    }
    .buttonStyle(.ardiaRow)
    Divider()
    Button {} label: {
      Label("Bookmarks", systemImage: "book")
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .padding(.horizontal, Spacing.page)
    }
    .buttonStyle(.ardiaRow)
  }
  .tint(.primary)
}
