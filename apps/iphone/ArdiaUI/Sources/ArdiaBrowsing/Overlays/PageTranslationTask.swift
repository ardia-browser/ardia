#if canImport(UIKit) && canImport(Translation)
import ArdiaWeb
import SwiftUI
import Translation

struct PageTranslationTask: ViewModifier {
  let tab: WebTab?

  @State private var configuration: TranslationSession.Configuration?

  func body(content: Content) -> some View {
    content
      .translationTask(configuration) { session in
        await tab?.translatePage(using: session)
      }
      .onChange(of: tab?.state.translationRequest, initial: true) { _, request in
        guard let request else { return }
        let source = Locale.Language(identifier: request.source)
        let target = Locale.Language(identifier: request.target)
        if configuration?.source == source, configuration?.target == target {
          configuration?.invalidate()
        } else {
          configuration = TranslationSession.Configuration(source: source, target: target)
        }
      }
  }
}
#endif
