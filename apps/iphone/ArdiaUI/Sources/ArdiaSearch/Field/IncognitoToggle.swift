import ArdiaDesign
import SwiftUI

struct IncognitoToggle: View {
  let isOn: Bool
  let showsWord: Bool
  let toggle: () -> Void

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.haptics) private var haptics

  var body: some View {
    HStack(spacing: 2) {
      if isOn, showsWord {
        Text("Incognito")
          .font(.system(size: 13, weight: .semibold))
          .foregroundStyle(Color(red: 235 / 255, green: 235 / 255, blue: 245 / 255).opacity(0.55))
          .lineLimit(1)
          .fixedSize()
          .onTapGesture(perform: flip)
          .accessibilityHidden(true)
          .transition(.opacity.combined(with: .offset(x: reduceMotion ? 0 : 25)))
      }
      Button(action: flip) {
        IncognitoEyes(isOpen: !isOn, size: IncognitoEyes.Size.searchToggle)
          .foregroundStyle(isOn ? .primary : .tertiary)
          .frame(width: HitTarget.minimum, height: HitTarget.minimum)
          .contentShape(.rect)
      }
      .buttonStyle(.plain)
      .accessibilityLabel("Incognito")
      .accessibilityValue(isOn ? "On" : "Off")
      .accessibilityAddTraits(.isToggle)
    }
    .animation(Motion.fade, value: isOn)
  }

  private func flip() {
    haptics?.play(.selection)
    toggle()
  }
}

extension Color {
  static var separator: Color {
    #if canImport(UIKit)
    Color(uiColor: .separator)
    #else
    Color(nsColor: .separatorColor)
    #endif
  }
}
