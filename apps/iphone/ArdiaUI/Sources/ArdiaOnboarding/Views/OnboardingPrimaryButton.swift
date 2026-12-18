import ArdiaDesign
import SwiftUI

struct OnboardingPrimaryButton: View {
  let title: String
  let action: () -> Void

  @Environment(\.onboardingAccent) private var accent

  var body: some View {
    Button(action: action) {
      Text(title)
        .font(.body.weight(.semibold))
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity, minHeight: OnboardingLayout.primaryHeight)
    }
    .buttonStyle(.glassProminent)
    .buttonBorderShape(.capsule)
    .controlSize(.large)
    .tint(RGBA(accent.fill).color)
  }
}
