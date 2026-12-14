#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct SiteSettingsPage: View {
  let facts: PageMenuFacts
  let onBack: (() -> Void)?
  let onClose: () -> Void
  let perform: (PageMenuAction) -> Void

  private var site: SiteFacts { facts.site }
  private var canZoomIn: Bool { PageMenuLayout.nextZoom(site.zoomPercent, steps: site.zoomSteps, up: true) > site.zoomPercent }
  private var canZoomOut: Bool { PageMenuLayout.nextZoom(site.zoomPercent, steps: site.zoomSteps, up: false) < site.zoomPercent }
  private var dividerLeading: CGFloat { Spacing.page + SettingsIconTile.side + Spacing.small }

  var body: some View {
    VStack(spacing: PageMenuLayout.spacing) {
      headerCapsule
      siteControlsCard
      if !facts.isPrivate, !site.permissions.isEmpty {
        permissionsCard
      }
      allSiteSettingsCard
    }
  }

  private var headerCapsule: some View {
    HStack(spacing: 0) {
      if let onBack {
        Button(action: onBack) {
          Image(systemName: "chevron.left")
            .font(.system(size: 17, weight: .semibold))
            .foregroundStyle(.primary)
            .frame(width: 44, height: 46)
            .contentShape(.rect)
        }
        .buttonStyle(.ardiaGlyphOnGlass)
        .accessibilityLabel(Text("Back"))
      } else {
        Color.clear.frame(width: 44, height: 46)
      }

      Text(site.host)
        .font(.subheadline.weight(.semibold))
        .foregroundStyle(.primary)
        .lineLimit(1)
        .truncationMode(.tail)
        .frame(maxWidth: .infinity)

      Button(action: onClose) {
        Image(systemName: "xmark")
          .font(.system(size: 15, weight: .semibold))
          .foregroundStyle(.secondary)
          .frame(width: 44, height: 46)
          .contentShape(.rect)
      }
      .buttonStyle(.ardiaGlyphOnGlass)
      .accessibilityLabel(Text("Close"))
    }
    .padding(.horizontal, Spacing.hairline)
    .frame(minHeight: 46)
    .background(
      Color(.secondarySystemGroupedBackground),
      in: UnevenRoundedRectangle(
        topLeadingRadius: PageMenuLayout.capsuleTopCorner,
        bottomLeadingRadius: PageMenuLayout.groupCorner,
        bottomTrailingRadius: PageMenuLayout.groupCorner,
        topTrailingRadius: PageMenuLayout.capsuleTopCorner,
        style: .continuous
      )
    )
  }

  private var siteControlsCard: some View {
    VStack(spacing: 0) {
      blockersRow
      Divider().padding(.leading, dividerLeading)
      toggleRow(
        title: String(localized: "Night Shade"),
        systemImage: "moon.fill",
        tint: SettingsTint.indigo,
        isOn: Binding(get: { site.nightShade }, set: { perform(.setNightShade($0)) })
      )
      Divider().padding(.leading, dividerLeading)
      zoomRow
      Divider().padding(.leading, dividerLeading)
      toggleRow(
        title: String(localized: "Desktop Site"),
        systemImage: "desktopcomputer",
        tint: SettingsTint.neutral,
        isOn: Binding(get: { site.desktopSite }, set: { perform(.setDesktopSite($0)) })
      )
    }
    .background(Color(.secondarySystemGroupedBackground))
    .clipShape(.rect(cornerRadius: PageMenuLayout.groupCorner, style: .continuous))
  }

  private var permissionsCard: some View {
    VStack(spacing: 0) {
      ForEach(Array(site.permissions.enumerated()), id: \.element) { index, kind in
        if index > 0 { Divider().padding(.leading, dividerLeading) }
        toggleRow(
          title: SitePermissionWords.title(kind),
          systemImage: SitePermissionWords.systemImage(kind),
          tint: SettingsTint.teal,
          isOn: Binding(get: { true }, set: { if !$0 { perform(.revoke(kind)) } })
        )
      }
    }
    .background(Color(.secondarySystemGroupedBackground))
    .clipShape(.rect(cornerRadius: PageMenuLayout.groupCorner, style: .continuous))
  }

  private var allSiteSettingsCard: some View {
    Button { perform(.allSiteSettings) } label: {
      HStack(spacing: Spacing.small) {
        SettingsIconTile(systemImage: "globe", tint: SettingsTint.teal)
        Text(String(localized: "All Site Settings"))
          .font(.body)
          .foregroundStyle(.primary)
        Spacer(minLength: Spacing.tight)
        Image(systemName: "chevron.right")
          .font(.footnote.weight(.semibold))
          .foregroundStyle(.tertiary)
          .accessibilityHidden(true)
      }
      .padding(.horizontal, Spacing.page)
      .frame(minHeight: 52)
      .contentShape(.rect)
    }
    .buttonStyle(.ardiaRow)
    .background(Color(.secondarySystemGroupedBackground))
    .clipShape(
      ConcentricRectangle(
        uniformTopCorners: .fixed(PageMenuLayout.groupCorner),
        uniformBottomCorners: .concentric(minimum: .fixed(PageMenuLayout.groupCorner))
      )
    )
  }

  private var blockersRow: some View {
    HStack(spacing: Spacing.small) {
      SettingsIconTile(systemImage: facts.blockersOn ? "hand.raised.fill" : "hand.raised.slash.fill", tint: SettingsTint.red)
      VStack(alignment: .leading, spacing: 2) {
        Text(String(localized: "Content Blockers"))
          .font(.body)
          .foregroundStyle(.primary)
        if facts.blockersOn, facts.blockedCount > 0 {
          Text("\(facts.blockedCount.formatted()) blocked")
            .font(.footnote)
            .monospacedDigit()
            .foregroundStyle(.secondary)
        }
      }
      Spacer(minLength: Spacing.tight)
      Toggle(String(localized: "Content Blockers"), isOn: Binding(get: { facts.blockersOn }, set: { perform(.setBlockers($0)) }))
        .labelsHidden()
        .tint(.green)
    }
    .padding(.horizontal, Spacing.page)
    .frame(minHeight: 52)
  }

  private func toggleRow(title: String, systemImage: String, tint: RGB, isOn: Binding<Bool>) -> some View {
    HStack(spacing: Spacing.small) {
      SettingsIconTile(systemImage: systemImage, tint: tint)
      Text(title)
        .font(.body)
        .foregroundStyle(.primary)
      Spacer(minLength: Spacing.tight)
      Toggle(title, isOn: isOn)
        .labelsHidden()
        .tint(.green)
    }
    .padding(.horizontal, Spacing.page)
    .frame(minHeight: 52)
  }

  private var zoomRow: some View {
    HStack(spacing: Spacing.small) {
      SettingsIconTile(systemImage: "textformat.size", tint: SettingsTint.blue)
      Text(String(localized: "Page Zoom"))
        .font(.body)
        .foregroundStyle(.primary)
      Spacer(minLength: Spacing.tight)
      HStack(spacing: 0) {
        Button {
          perform(.setZoom(percent: PageMenuLayout.nextZoom(site.zoomPercent, steps: site.zoomSteps, up: false)))
        } label: {
          Image(systemName: "minus")
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(facts.isWebPage && canZoomOut ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
            .frame(width: 34, height: 32)
            .contentShape(.rect)
        }
        .buttonStyle(.ardiaGlyphOnGlass)
        .disabled(!facts.isWebPage || !canZoomOut)
        .accessibilityLabel(Text("Zoom Out"))

        Button {
          perform(.setZoom(percent: 100))
        } label: {
          Text(PageMenuLayout.zoomLabel(site.zoomPercent))
            .font(.subheadline.weight(.medium))
            .monospacedDigit()
            .foregroundStyle(facts.isWebPage ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
            .frame(minWidth: 48, minHeight: 32)
            .contentShape(.rect)
        }
        .buttonStyle(.ardiaGlyphOnGlass)
        .disabled(!facts.isWebPage)
        .accessibilityLabel(Text("Reset Zoom"))
        .accessibilityValue(Text(PageMenuLayout.zoomLabel(site.zoomPercent)))

        Button {
          perform(.setZoom(percent: PageMenuLayout.nextZoom(site.zoomPercent, steps: site.zoomSteps, up: true)))
        } label: {
          Image(systemName: "plus")
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(facts.isWebPage && canZoomIn ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
            .frame(width: 34, height: 32)
            .contentShape(.rect)
        }
        .buttonStyle(.ardiaGlyphOnGlass)
        .disabled(!facts.isWebPage || !canZoomIn)
        .accessibilityLabel(Text("Zoom In"))
      }
      .background(Color(.tertiarySystemFill), in: Capsule())
    }
    .padding(.horizontal, Spacing.page)
    .frame(minHeight: 52)
    .disabled(!facts.isWebPage)
  }
}
#endif
