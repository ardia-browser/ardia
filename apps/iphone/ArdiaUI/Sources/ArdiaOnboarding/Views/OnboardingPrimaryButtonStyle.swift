import ArdiaDesign
import SwiftUI

struct OnboardingPrimaryButtonStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    OnboardingPrimaryBody(label: configuration.label, isPressed: configuration.isPressed)
  }
}

private struct OnboardingPrimaryBody<Label: View>: View {
  let label: Label
  let isPressed: Bool

  @Environment(\.onboardingAccent) private var accent
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    let visual = PressKind.filled.visual(pressed: isPressed, reduceMotion: reduceMotion)
    let shape = RoundedRectangle(cornerRadius: OnboardingLayout.primaryRadius, style: .continuous)
    label
      .font(.body.weight(.semibold))
      .multilineTextAlignment(.center)
      .foregroundStyle(RGBA(accent.onFill).color)
      .padding(.horizontal, Spacing.medium)
      .padding(.vertical, Spacing.small)
      .frame(maxWidth: .infinity, minHeight: OnboardingLayout.primaryHeight)
      .background(RGBA(accent.fill).color, in: shape)
      .contentShape(shape)
      .brightness(visual.brightness)
      .scaleEffect(visual.scale)
      .animation((isPressed ? PressTiming.down : PressTiming.up).animation, value: isPressed)
  }
}

extension ButtonStyle where Self == OnboardingPrimaryButtonStyle {
  static var onboardingPrimary: OnboardingPrimaryButtonStyle { OnboardingPrimaryButtonStyle() }
}
