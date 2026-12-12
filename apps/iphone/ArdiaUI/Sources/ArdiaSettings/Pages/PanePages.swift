#if os(iOS)
import ArdiaDesign
import SwiftUI

extension SettingsStorage {
  func binding(_ key: SettingsKey) -> Binding<Bool> {
    Binding(get: { self.bool(key) }, set: { self.setBool(key, $0) })
  }

  func choiceBinding<Choice: SettingsChoice>(_ key: SettingsKey, as type: Choice.Type) -> Binding<Choice> {
    Binding(get: { self.choice(key, as: type) }, set: { self.setChoice(key, $0) })
  }
}

struct GeneralPage: View {
  let services: any SettingsServices
  @Environment(\.settingsActions) private var actions

  var body: some View {
    Form {
      if SettingsPage.defaultBrowser.isOffered(services.offers) {
        Section(String(localized: "Default browser")) {
          NavigationLink(value: SettingsPage.defaultBrowser) {
            DescriptionLabel(title: String(localized: "Default browser"), detail: String(localized: "Make Ardia your default browser."))
          }
        }
      }
      Section {
        Picker(String(localized: "Open app links in"), selection: services.choiceBinding(.appLinks, as: AppLinks.self)) {
          ForEach(AppLinks.allCases) { Text($0.title).tag($0) }
        }
        .pickerStyle(.menu)
        .tint(.secondary)
      } header: {
        Text("Links")
      } footer: {
        Text(SettingsCopy.linksFooter)
      }
      Section(String(localized: "Privacy")) {
        NavigationLink(value: SettingsPage.clearData) {
          DescriptionLabel(title: String(localized: "Clear browsing data"), detail: String(localized: "History, cookies and cached files."))
        }
        Toggle(isOn: services.binding(.clearDataOnExit)) {
          DescriptionLabel(title: String(localized: "Clear data on exit"), detail: SettingsCopy.clearOnExitDetail)
        }
        Toggle(String(localized: "Share anonymous usage stats"), isOn: services.binding(.telemetrySharing))
        NavigationLink(String(localized: "What’s Sent"), value: SettingsPage.whatsSent)
      }
      Section(String(localized: "About")) {
        Button { actions.run(.setUpAgain) } label: {
          DescriptionLabel(title: String(localized: "Set up Ardia again"), detail: String(localized: "Shows the welcome screens again."))
            .foregroundStyle(.primary)
        }
        NavigationLink(String(localized: "About Ardia"), value: SettingsPage.about)
      }
    }
    .settingsChrome(SettingsPage.general.title)
  }
}

struct TabsPage: View {
  let services: any SettingsServices
  @Environment(\.settingsActions) private var actions

  var body: some View {
    let grid = services.bool(.deckGrid)
    Form {
      Section {
        CheckRow(title: TabViewStyle.stack.title, isChecked: !grid) { services.setBool(.deckGrid, false) }
        CheckRow(title: TabViewStyle.grid.title, isChecked: grid) { services.setBool(.deckGrid, true) }
      } header: {
        Text("Tab view")
      } footer: {
        Text(SettingsCopy.tabsStyleFooter)
      }
      Section {
        Picker(String(localized: "Archive inactive tabs"), selection: services.choiceBinding(.autoArchiveInterval, as: TabArchiveInterval.self)) {
          ForEach(TabArchiveInterval.allCases) { Text($0.title).tag($0) }
        }
        .pickerStyle(.menu)
        .tint(.secondary)
      } header: {
        Text("Clean up")
      } footer: {
        Text(SettingsCopy.archiveFooter)
      }
      Section(String(localized: "Export")) {
        Button { actions.run(.exportTabs) } label: {
          DescriptionLabel(title: String(localized: "Export open tabs"), detail: String(localized: "Share a list of every open tab."))
            .foregroundStyle(.primary)
        }
      }
    }
    .settingsChrome(SettingsPage.tabs.title)
  }
}

struct PictureInPicturePage: View {
  let services: any SettingsServices

  var body: some View {
    Form {
      Section {
        Toggle(String(localized: "Keep playing in the background"), isOn: services.binding(.keepsPlaying))
        Toggle(String(localized: "Mini player"), isOn: services.binding(.miniPlayer))
        if services.offers.spacesSplit, services.bool(.miniPlayer) {
          Toggle(String(localized: "Show in every space"), isOn: services.binding(.miniPlayerEverySpace))
        }
        Picker(String(localized: "Skip length"), selection: Binding(
          get: { SkipLength(rawValue: Int(services.number(.mediaSkipSeconds))) ?? .fifteen },
          set: { services.set(.mediaSkipSeconds, to: .number(Double($0.rawValue))) }
        )) {
          ForEach(SkipLength.allCases) { Text($0.title).tag($0) }
        }
        .pickerStyle(.menu)
        .tint(.secondary)
      }
    }
    .settingsChrome(SettingsPage.pictureInPicture.title)
  }
}

struct SearchPage: View {
  let services: any SettingsServices

  var body: some View {
    Form {
      Section(String(localized: "Search engine")) {
        NavigationLink(value: SettingsPage.searchEngine) {
          LabeledContent(String(localized: "Search engine"), value: services.syncedEngine ?? SettingsCopy.searchEngineName(services.text(.searchEngine) ?? "google", engines: services.engines))
        }
        Toggle(isOn: services.binding(.searchSuggestions)) {
          DescriptionLabel(title: String(localized: "Search suggestions"), detail: String(localized: "Suggestions from your search engine as you type."))
        }
      }
    }
    .settingsChrome(SettingsPage.search.title)
  }
}

struct SearchEnginePage: View {
  let services: any SettingsServices

  var body: some View {
    Form {
      if let synced = services.syncedEngine {
        Section {
          LabeledContent(String(localized: "From Your Mac"), value: synced)
        } footer: {
          Text("Set on your Mac.")
        }
      } else {
        Section {
          let selected = services.text(.searchEngine) ?? "google"
          ForEach(services.engines) { engine in
            CheckRow(title: engine.name, isChecked: engine.id == selected) { services.set(.searchEngine, to: .text(engine.id)) }
          }
        }
      }
    }
    .settingsChrome(SettingsPage.searchEngine.title)
  }
}

struct ExperimentalPage: View {
  let services: any SettingsServices

  var body: some View {
    Form {
      if services.offers.pinchToSummarize {
        Section {
          Toggle(String(localized: "Pinch to Summarize"), isOn: services.binding(.pageSummaries))
        } footer: {
          Text("Pinch to Summarize writes a short summary on this iPhone when you pinch in on a page or choose Summarize Page in the page menu.")
        }
      }
    }
    .settingsChrome(SettingsPage.experimental.title)
  }
}
#endif
