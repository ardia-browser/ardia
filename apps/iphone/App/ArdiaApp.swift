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
  @State private var deck: DeckController
  @State private var library: LibraryStore
  private let launch: LaunchOptions

  init() {
    let launch = BuildFlags.isTestBuild ? LaunchOptions(arguments: ProcessInfo.processInfo.arguments) : LaunchOptions()
    let model = AppModel(core: CoreBootstrap.services(), background: SystemBackgroundWork())
    let arguments = ProcessInfo.processInfo.arguments
    let deck = BuildFlags.isTestBuild ? DeckDemo.controller(app: model, arguments: arguments) : DeckController(app: model)
    let library = BuildFlags.isTestBuild ? LibraryDemo.store(arguments: arguments) : LibraryStore(source: PreviewLibrarySource())
    model.apply(launch)
    self.launch = launch
    _model = State(initialValue: model)
    _deck = State(initialValue: deck)
    _library = State(initialValue: library)
  }

  var body: some Scene {
    WindowGroup {
      RootView(model: model, features: .ardia)
        .environment(deck)
        .environment(library)
        .environment(\.deckTransition, deck.transition)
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
