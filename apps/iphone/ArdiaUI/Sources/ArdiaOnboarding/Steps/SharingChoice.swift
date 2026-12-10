import ArdiaDesign
import SwiftUI

struct SharingChoice: View {
  @Environment(OnboardingController.self) private var controller

  var body: some View {
    VStack(spacing: OnboardingLayout.sharingGap) {
      Toggle(isOn: controller.binding(for: .telemetrySharing)) {
        HStack(spacing: Spacing.small) {
          SettingsIconTile(systemImage: "checkmark.shield", tint: SettingsTint.neutral)
          Text("Share Anonymous Usage Stats")
            .font(.body)
        }
      }
      .tint(ColorRoles.settingsSwitchTint)
      .padding(.horizontal, OnboardingLayout.rowInset)
      .frame(minHeight: OnboardingLayout.browserStepHeight)
      .background(OnboardingInk.groupFill.style, in: .rect(cornerRadius: Radius.card, style: .continuous))
      Text("You can change this in Settings.")
        .font(.footnote)
        .multilineTextAlignment(.center)
        .foregroundStyle(OnboardingInk.subtitle.style)
    }
  }
}
