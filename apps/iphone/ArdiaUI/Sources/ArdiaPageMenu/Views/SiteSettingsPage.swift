#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct SiteSettingsSheet: View {
  let source: any PageMenuSource
  @Environment(AppModel.self) private var model
  @State private var heldBlockers: Bool?
  @State private var pending: PageMenuAction?

  var body: some View {
    NavigationStack {
      if let facts = source.facts {
        SiteSettingsPage(facts: shown(facts), perform: run)
          .toolbar {
            ToolbarItem(placement: .confirmationAction) {
              Button(String(localized: "Done"), systemImage: "checkmark") { model.send(.dismissSheet) }
            }
          }
      } else {
        ContentUnavailableView(String(localized: "No Page"), systemImage: "safari")
          .background(Color(.systemGroupedBackground))
      }
    }
    .presentationDetents([.medium])
    .presentationDragIndicator(.visible)
    .onDisappear {
      if let pending { source.perform(pending) }
    }
  }

  private func shown(_ facts: PageMenuFacts) -> PageMenuFacts {
    var facts = facts
    if let heldBlockers { facts.blockersOn = heldBlockers }
    return facts
  }

  private func run(_ action: PageMenuAction) {
    if case .setBlockers(let on) = action { heldBlockers = on }
    guard PageMenuLayout.closesMenu(action) else {
      source.perform(action)
      return
    }
    if PageMenuLayout.runsAfterDismissal(action) {
      pending = action
    } else {
      source.perform(action)
    }
    model.send(.dismissSheet)
  }
}

struct SiteSettingsPage: View {
  let facts: PageMenuFacts
  let perform: (PageMenuAction) -> Void

  private var site: SiteFacts { facts.site }
  private var canZoomIn: Bool { PageMenuLayout.nextZoom(site.zoomPercent, steps: site.zoomSteps, up: true) > site.zoomPercent }
  private var canZoomOut: Bool { PageMenuLayout.nextZoom(site.zoomPercent, steps: site.zoomSteps, up: false) < site.zoomPercent }

  var body: some View {
    Form {
      Section {
        blockersRow
        Toggle(isOn: Binding(get: { site.nightShade }, set: { perform(.setNightShade($0)) })) {
          rowLabel(String(localized: "Night Shade"), systemImage: "moon.fill", tint: SettingsTint.indigo)
        }
        .tint(.green)
        zoomRow
        Toggle(isOn: Binding(get: { site.desktopSite }, set: { perform(.setDesktopSite($0)) })) {
          rowLabel(String(localized: "Desktop Site"), systemImage: "desktopcomputer", tint: SettingsTint.neutral)
        }
        .tint(.green)
      }
      if !facts.isPrivate, !site.permissions.isEmpty {
        Section(String(localized: "Permissions")) {
          ForEach(site.permissions, id: \.self) { kind in
            Toggle(isOn: Binding(get: { true }, set: { if !$0 { perform(.revoke(kind)) } })) {
              rowLabel(SitePermissionWords.title(kind), systemImage: SitePermissionWords.systemImage(kind), tint: SettingsTint.teal)
            }
            .tint(.green)
          }
        }
      }
      Section {
        Button { perform(.allSiteSettings) } label: {
          HStack(spacing: Spacing.small) {
            SettingsIconTile(systemImage: "globe", tint: SettingsTint.teal)
            Text(String(localized: "All Site Settings"))
              .foregroundStyle(.primary)
            Spacer(minLength: 0)
            Image(systemName: "chevron.right")
              .font(.footnote.weight(.semibold))
              .foregroundStyle(.tertiary)
              .accessibilityHidden(true)
          }
        }
        .tint(.primary)
      }
    }
    .navigationTitle(site.host)
    .navigationBarTitleDisplayMode(.inline)
    .toolbar(.visible, for: .navigationBar)
  }

  private var blockersRow: some View {
    Toggle(isOn: Binding(get: { facts.blockersOn }, set: { perform(.setBlockers($0)) })) {
      HStack(spacing: Spacing.small) {
        SettingsIconTile(systemImage: facts.blockersOn ? "hand.raised.fill" : "hand.raised.slash.fill", tint: SettingsTint.red)
        VStack(alignment: .leading, spacing: 2) {
          Text(String(localized: "Content Blockers"))
            .foregroundStyle(.primary)
          if facts.blockersOn, facts.blockedCount > 0 {
            Text("\(facts.blockedCount.formatted()) blocked")
              .font(.footnote)
              .monospacedDigit()
              .foregroundStyle(.secondary)
          }
        }
      }
    }
    .tint(.green)
  }

  private var zoomRow: some View {
    HStack(spacing: Spacing.small) {
      rowLabel(String(localized: "Page Zoom"), systemImage: "textformat.size", tint: SettingsTint.blue)
      Spacer(minLength: 0)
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
        .buttonStyle(.borderless)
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
        .buttonStyle(.borderless)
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
        .buttonStyle(.borderless)
        .disabled(!facts.isWebPage || !canZoomIn)
        .accessibilityLabel(Text("Zoom In"))
      }
      .background(Color(.tertiarySystemFill), in: Capsule())
    }
    .disabled(!facts.isWebPage)
  }

  private func rowLabel(_ title: String, systemImage: String, tint: RGB) -> some View {
    HStack(spacing: Spacing.small) {
      SettingsIconTile(systemImage: systemImage, tint: tint)
      Text(title)
        .foregroundStyle(.primary)
    }
  }
}
#endif
