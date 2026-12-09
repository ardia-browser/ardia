import ArdiaBrowsing
import ArdiaDeck
import ArdiaDesign
import ArdiaLibrary
import ArdiaOnboarding
import ArdiaPageMenu
import ArdiaSearch
import ArdiaSettings
import ArdiaShell
import ArdiaStart
import SwiftUI

@main
struct ArdiaApp: App {
  @UIApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
  @State private var model: AppModel
  private let launch: LaunchOptions

  init() {
    let launch = BuildFlags.isTestBuild ? LaunchOptions(arguments: ProcessInfo.processInfo.arguments) : LaunchOptions()
    let model = AppModel(core: CoreBootstrap.services(), background: SystemBackgroundWork())
    model.apply(launch)
    self.launch = launch
    _model = State(initialValue: model)
  }

  var body: some Scene {
    WindowGroup {
      RootView(model: model, features: .ardia)
        .preferredColorScheme(launch.scheme.map { $0 == .dark ? .dark : .light })
    }
  }
}

extension ShellFeatures {
  static let ardia = ShellFeatures(
    start: { AnyView(StartRoot()) },
    browsing: { AnyView(BrowsingRoot()) },
    deck: { AnyView(DeckRoot()) },
    search: { AnyView(SearchRoot()) },
    sheet: { route in
      switch route {
      case .pageMenu, .share: AnyView(PageMenuRoot(route: route))
      case .settings, .passwordsPicker: AnyView(SettingsRoot(route: route))
      case .library, .archive, .spaces: AnyView(LibraryRoot(route: route))
      }
    },
    cover: { route in
      switch route {
      case .voiceSearch: AnyView(VoiceSearchRoot())
      case .reader, .browseForMe, .scanner: AnyView(ReaderRoot(route: route))
      }
    },
    onboarding: { AnyView(OnboardingRoot()) }
  )
}
