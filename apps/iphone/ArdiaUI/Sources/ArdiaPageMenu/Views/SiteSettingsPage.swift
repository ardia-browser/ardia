#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct SiteSettingsSheet: View {
  let source: any PageMenuSource
  @Environment(AppModel.self) private var model
  @State private var heldBlockers: Bool?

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
  }

  private func shown(_ facts: PageMenuFacts) -> PageMenuFacts {
    var facts = facts
    if let heldBlockers { facts.blockersOn = heldBlockers }
    return facts
  }

  private func run(_ action: PageMenuAction) {
    if case .setBlockers(let on) = action { heldBlockers = on }
    source.perform(action)
    if PageMenuLayout.closesMenu(action) {
      model.send(.dismissSheet)
    }
  }
}

struct SiteSettingsPage: View {
  let facts: PageMenuFacts
  let perform: (PageMenuAction) -> Void

  private var site: SiteFacts { facts.site }

  var body: some View {
    Form {
      Section {
        blockersRow
        Toggle(isOn: Binding(get: { site.nightShade }, set: { perform(.setNightShade($0)) })) {
          Label(String(localized: "Night Shade"), systemImage: site.nightShade ? "moon.fill" : "moon")
        }
        .tint(.green)
        zoomRow
        Toggle(isOn: Binding(get: { site.desktopSite }, set: { perform(.setDesktopSite($0)) })) {
          Label(String(localized: "Desktop Site"), systemImage: "desktopcomputer")
        }
        .tint(.green)
      }
      if !facts.isPrivate, !site.permissions.isEmpty {
        Section(String(localized: "Permissions")) {
          ForEach(site.permissions, id: \.self) { kind in
            Toggle(isOn: Binding(get: { true }, set: { if !$0 { perform(.revoke(kind)) } })) {
              Label(SitePermissionWords.title(kind), systemImage: SitePermissionWords.systemImage(kind))
            }
            .tint(.green)
          }
        }
      }

    }
    .labelStyle(SiteLabelStyle())
    .navigationTitle(site.host)
    .navigationBarTitleDisplayMode(.inline)
    .toolbar(.visible, for: .navigationBar)
  }

  private var blockersRow: some View {
    Toggle(isOn: Binding(get: { facts.blockersOn }, set: { perform(.setBlockers($0)) })) {
      HStack(spacing: Spacing.tight) {
        Label(String(localized: "Content Blockers"), systemImage: "hand.raised")
        Spacer(minLength: 0)
        if facts.blockersOn, facts.blockedCount > 0 {
          Text(facts.blockedCount.formatted())
            .font(.subheadline)
            .monospacedDigit()
            .foregroundStyle(.secondary)
        }
      }
    }
    .tint(.green)
  }

  private var zoomRow: some View {
    HStack(spacing: Spacing.small) {
      Label(String(localized: "Page Zoom"), systemImage: "textformat.size")
      Spacer(minLength: 0)
      Button(PageMenuLayout.zoomLabel(site.zoomPercent)) { perform(.setZoom(percent: 100)) }
        .buttonStyle(.borderless)
        .monospacedDigit()
        .foregroundStyle(.secondary)
        .accessibilityLabel(Text("Reset Zoom"))
        .accessibilityValue(Text(PageMenuLayout.zoomLabel(site.zoomPercent)))
      Stepper(String(localized: "Page Zoom")) {
        perform(.setZoom(percent: PageMenuLayout.nextZoom(site.zoomPercent, steps: site.zoomSteps, up: true)))
      } onDecrement: {
        perform(.setZoom(percent: PageMenuLayout.nextZoom(site.zoomPercent, steps: site.zoomSteps, up: false)))
      }
      .labelsHidden()
    }
    .disabled(!facts.isWebPage)
  }
}

private struct SiteLabelStyle: LabelStyle {
  func makeBody(configuration: Configuration) -> some View {
    Label {
      configuration.title
    } icon: {
      configuration.icon.foregroundStyle(Color.primary)
    }
  }
}
#endif
