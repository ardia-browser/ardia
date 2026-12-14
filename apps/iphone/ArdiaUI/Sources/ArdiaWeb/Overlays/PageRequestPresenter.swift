#if canImport(UIKit)
import SwiftUI

public struct PageRequestPresenter: ViewModifier {
  let page: PageState

  public init(page: PageState) {
    self.page = page
  }

  @State private var shown: PageRequest?
  @State private var dismissedAt: ContinuousClock.Instant?
  @State private var text = ""
  @State private var user = ""
  @State private var password = ""

  private static let settle = Duration.milliseconds(450)

  public func body(content: Content) -> some View {
    content
      .alert(
        shown?.copy.title ?? "",
        isPresented: Binding(
          get: { shown != nil },
          set: { isShown in if !isShown { dismissed() } }
        ),
        presenting: shown
      ) { request in
        actions(for: request)
      } message: { request in
        if let message = request.copy.message { Text(message) }
      }
      .task(id: page.request?.id) { await present(page.request) }
  }

  private func present(_ next: PageRequest?) async {
    guard let next else {
      if shown != nil { dismissed() }
      return
    }
    guard shown?.id != next.id else { return }
    if shown != nil { dismissed() }
    if let dismissedAt {
      let wait = Self.settle - (ContinuousClock.now - dismissedAt)
      if wait > .zero { try? await Task.sleep(for: wait) }
    }
    guard !Task.isCancelled, page.request?.id == next.id else { return }
    text = ""
    user = ""
    password = ""
    if case .text(let value) = next.copy.field { text = value }
    shown = next
  }

  private func dismissed() {
    guard let request = shown else { return }
    shown = nil
    dismissedAt = .now
    if page.request?.id == request.id { page.finish(request, with: .declined) }
  }

  @ViewBuilder
  private func actions(for request: PageRequest) -> some View {
    switch request.copy.field {
    case .text:
      TextField("", text: $text)
    case .credentials:
      TextField(String(localized: "User Name"), text: $user)
        .textContentType(.username)
        .textInputAutocapitalization(.never)
      SecureField(String(localized: "Password"), text: $password)
        .textContentType(.password)
    case nil:
      EmptyView()
    }
    if let cancel = request.copy.cancel {
      Button(cancel, role: .cancel) { page.finish(request, with: .declined) }
    }
    if let alternative = request.copy.alternative {
      Button(alternative) { page.finish(request, with: .alternative) }
    }
    Button(request.copy.confirm) {
      switch request.copy.field {
      case .text: page.finish(request, with: .text(text))
      case .credentials: page.finish(request, with: .credential(user: user, password: password))
      case nil: page.finish(request, with: .accepted)
      }
    }
    .keyboardShortcut(.defaultAction)
  }
}
#endif
