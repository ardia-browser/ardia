#if canImport(UIKit)
import ArdiaDesign
import ArdiaShell
import ArdiaWeb
import SwiftUI

public struct SummaryRoot: View {
  @Environment(AppModel.self) private var model
  @State private var tab: WebTab?
  @State private var lastPhase: SummaryPhase?

  public init(session: WebSession = .shared) {
    _tab = State(initialValue: session.liveTab)
    _lastPhase = State(initialValue: session.liveTab?.state.summary)
  }

  public var body: some View {
    Group {
      if let tab, let phase = tab.state.summary ?? lastPhase {
        SummaryStage(
          phase: phase, title: tab.state.title, host: tab.state.barHost, isPrivate: tab.isPrivate,
          share: { text in TextShare.present(text) },
          close: { model.send(.dismissCover) }
        )
      } else {
        Color(uiColor: .systemBackground).ignoresSafeArea()
      }
    }
    .onChange(of: tab?.state.summary, initial: true) { _, phase in
      if let phase { lastPhase = phase } else { model.send(.dismissCover) }
    }
    .onDisappear { tab?.closeSummary() }
  }
}
#endif
