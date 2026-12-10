import SwiftUI

public enum GlassClarity: String, CaseIterable, Sendable, Codable {
  case frosted
  case clear

  public var title: String {
    switch self {
    case .frosted: String(localized: "Frosted")
    case .clear: String(localized: "Clear")
    }
  }

  public var glass: Glass {
    switch self {
    case .frosted: .regular
    case .clear: .clear
    }
  }
}

public enum GlassTokens {
  public static let barMergeSpacing: CGFloat = 12
  public static let deckHeaderSpacing: CGFloat = 8

  public static func glass(
    clarity: GlassClarity = .frosted,
    interactive: Bool,
    tint: RGBA?,
    incognito: Bool
  ) -> Glass {
    var glass = clarity.glass
    if let tint, !incognito { glass = glass.tint(tint.color) }
    return glass.interactive(interactive)
  }
}

private struct MaterializedGlass<S: Shape>: ViewModifier {
  let isShown: Bool
  let glass: Glass
  let shape: S

  func body(content: Content) -> some View {
    content
      .glassEffect(isShown ? glass : .identity, in: shape)
      .animation(Motion.glassMaterialize, value: isShown)
  }
}

private struct IncognitoGlassScheme: ViewModifier {
  let incognito: Bool
  @Environment(\.colorScheme) private var scheme

  func body(content: Content) -> some View {
    content.environment(\.colorScheme, incognito ? .dark : scheme)
  }
}

extension View {
  public func materializedGlass(_ isShown: Bool, _ glass: Glass = .regular, in shape: some Shape) -> some View {
    modifier(MaterializedGlass(isShown: isShown, glass: glass, shape: shape))
  }

  public func incognitoGlassScheme(_ incognito: Bool) -> some View {
    modifier(IncognitoGlassScheme(incognito: incognito))
  }

  public func roundMenuPreview() -> some View {
    #if os(iOS)
    contentShape(.contextMenuPreview, Circle())
    #else
    self
    #endif
  }
}

#Preview("Glass Controls") {
  @Previewable @State var shown = true
  ZStack {
    SpaceGradient(look: SpaceLook(preset: .blue), incognito: false, dark: false)
    VStack(spacing: Spacing.large) {
      GlassEffectContainer(spacing: GlassTokens.barMergeSpacing) {
        HStack(spacing: GlassTokens.barMergeSpacing) {
          Image(systemName: "square.on.square")
            .frame(width: BarInsets.control, height: BarInsets.control)
            .materializedGlass(shown, GlassTokens.glass(interactive: true, tint: nil, incognito: false), in: .circle)
          Image(systemName: "plus")
            .frame(maxWidth: .infinity, minHeight: BarInsets.control)
            .materializedGlass(shown, GlassTokens.glass(interactive: true, tint: SpaceInk.glassTint(for: SpaceLook(preset: .blue), incognito: false), incognito: false), in: .capsule)
          Image(systemName: "gearshape")
            .frame(width: BarInsets.control, height: BarInsets.control)
            .materializedGlass(shown, GlassTokens.glass(interactive: true, tint: nil, incognito: false), in: .circle)
        }
      }
      .padding(.horizontal, 38)
      Button(shown ? "Dematerialize" : "Materialize") { shown.toggle() }
        .buttonStyle(.glass)
    }
  }
}
