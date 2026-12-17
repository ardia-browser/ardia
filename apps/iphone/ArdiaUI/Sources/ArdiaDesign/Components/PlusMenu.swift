import SwiftUI
#if os(iOS)
import UIKit
#endif

nonisolated public enum HoldSignal: Hashable, Sendable {
  case touchDown
  case began(CGPoint)
  case moved(CGPoint)
  case ended
  case cancelled
}

nonisolated public enum HoldTiming {
  public static let duration: Duration = .milliseconds(300)
  public static let drift: CGFloat = 12
}

public struct PlusMenuItem: Identifiable {
  public let id: String
  public let title: String
  public let systemImage: String?
  public let subtitle: String?
  public let isDestructive: Bool
  public let children: [PlusMenuItem]
  public let action: () -> Void

  public init(
    _ title: String, systemImage: String? = nil, subtitle: String? = nil, isDestructive: Bool = false, id: String? = nil,
    action: @escaping () -> Void
  ) {
    self.id = id ?? title
    self.title = title
    self.systemImage = systemImage
    self.subtitle = subtitle
    self.isDestructive = isDestructive
    self.children = []
    self.action = action
  }

  public init(_ title: String, systemImage: String? = nil, submenu: [PlusMenuItem], id: String? = nil) {
    self.id = id ?? title
    self.title = title
    self.systemImage = systemImage
    self.subtitle = nil
    self.isDestructive = false
    self.children = submenu
    self.action = {}
  }

  var leaves: [PlusMenuItem] { children.isEmpty ? [self] : children.flatMap(\.leaves) }
}

private struct PlusMenuEntry: View {
  let item: PlusMenuItem

  var body: some View {
    if item.children.isEmpty {
      Button(role: item.isDestructive ? .destructive : nil, action: item.action) { label }
    } else {
      Menu {
        ForEach(item.children) { PlusMenuEntry(item: $0) }
      } label: {
        label
      }
    }
  }

  @ViewBuilder private var label: some View {
    if let symbol = item.systemImage {
      Label(item.title, systemImage: symbol)
    } else {
      Text(item.title)
    }
    if let subtitle = item.subtitle { Text(subtitle) }
  }
}

public struct PlusVoice {
  public var speaks: Bool
  public var hold: (HoldSignal) -> Void
  public var voiceSearch: () -> Void

  public init(speaks: Bool, hold: @escaping (HoldSignal) -> Void, voiceSearch: @escaping () -> Void) {
    self.speaks = speaks
    self.hold = hold
    self.voiceSearch = voiceSearch
  }

  public static let off = PlusVoice(speaks: false, hold: { _ in }, voiceSearch: {})
}

nonisolated public struct PlusMenuRequest: Hashable, Sendable {
  public let anchor: SearchAnchorID
  public let serial: Int

  public init(anchor: SearchAnchorID, serial: Int) {
    self.anchor = anchor
    self.serial = serial
  }
}

extension EnvironmentValues {
  @Entry public var plusMenuRequest: PlusMenuRequest? = nil
}

extension View {
  public func plusMenu(
    _ sections: [[PlusMenuItem]], anchor: SearchAnchorID, voice: PlusVoice, listsActions: Bool = true, hint: String? = nil
  ) -> some View {
    modifier(PlusMenuModifier(sections: sections, anchor: anchor, voice: voice, listsActions: listsActions, hint: hint))
  }
}

private struct PlusMenuModifier: ViewModifier {
  let sections: [[PlusMenuItem]]
  let anchor: SearchAnchorID
  let voice: PlusVoice
  let listsActions: Bool
  let hint: String?

  @Environment(\.plusMenuRequest) private var request
  @State private var host = PlusMenuHost()

  private var spokenHint: String {
    if voice.speaks { return String(localized: "Touch and hold to search by voice.") }
    return hint ?? String(localized: "Touch and hold for more options.")
  }

  func body(content: Content) -> some View {
    content
      .contextMenu {
        if !voice.speaks {
          ForEach(sections.indices, id: \.self) { index in
            if index > 0 { Divider() }
            ForEach(sections[index]) { PlusMenuEntry(item: $0) }
          }
        }
      }
      .background { PlusMenuButton(host: host, sections: sections).accessibilityHidden(true) }
      .holdGesture(isEnabled: voice.speaks, voice.hold)
      .accessibilityHint(spokenHint)
      .accessibilityActions {
        if voice.speaks {
          Button(String(localized: "Voice Search"), action: voice.voiceSearch)
        }
        if listsActions {
          ForEach(sections.flatMap(\.self).flatMap(\.leaves)) { item in
            Button(item.title, action: item.action)
          }
        }
      }
      .onChange(of: request) { _, request in
        guard let request, request.anchor == anchor else { return }
        host.open()
      }
  }
}

private final class PlusMenuHost {
  #if os(iOS)
  weak var button: UIButton?
  #endif

  func open() {
    #if os(iOS)
    guard let button, button.window != nil, button.menu?.children.isEmpty == false else { return }
    button.performPrimaryAction()
    #endif
  }
}

#if os(iOS)
private struct PlusMenuButton: UIViewRepresentable {
  let host: PlusMenuHost
  let sections: [[PlusMenuItem]]

  func makeUIView(context: Context) -> UIButton {
    let button = UIButton(type: .custom)
    button.showsMenuAsPrimaryAction = true
    button.isUserInteractionEnabled = false
    button.isAccessibilityElement = false
    return button
  }

  func updateUIView(_ button: UIButton, context: Context) {
    host.button = button
    button.menu = UIMenu(children: sections.map { section in
      UIMenu(options: .displayInline, children: section.map(Self.element))
    })
  }

  private static func element(_ item: PlusMenuItem) -> UIMenuElement {
    let image = item.systemImage.flatMap { UIImage(systemName: $0) }
    if !item.children.isEmpty {
      return UIMenu(title: item.title, image: image, children: item.children.map(element))
    }
    let action = UIAction(title: item.title, subtitle: item.subtitle, image: image, attributes: item.isDestructive ? .destructive : []) { _ in item.action() }
    return action
  }
}
#else
private struct PlusMenuButton: View {
  let host: PlusMenuHost
  let sections: [[PlusMenuItem]]

  var body: some View { Color.clear }
}
#endif

extension View {
  public func holdGesture(isEnabled: Bool, _ handle: @escaping (HoldSignal) -> Void) -> some View {
    #if os(iOS)
    gesture(HoldRecognizer(isEnabled: isEnabled, handle: handle))
    #else
    self
    #endif
  }
}

#if os(iOS)
private final class TouchDownLongPress: UILongPressGestureRecognizer {
  var touchDown: () -> Void = {}

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    super.touchesBegan(touches, with: event)
    if state == .possible { touchDown() }
  }
}

private struct HoldRecognizer: UIGestureRecognizerRepresentable {
  let isEnabled: Bool
  let handle: (HoldSignal) -> Void

  final class Coordinator: NSObject, UIGestureRecognizerDelegate {
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
      true
    }
  }

  func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

  func makeUIGestureRecognizer(context: Context) -> TouchDownLongPress {
    let recognizer = TouchDownLongPress()
    recognizer.delegate = context.coordinator
    recognizer.minimumPressDuration = HoldTiming.duration / .seconds(1)
    recognizer.allowableMovement = HoldTiming.drift
    return recognizer
  }

  func updateUIGestureRecognizer(_ recognizer: TouchDownLongPress, context: Context) {
    recognizer.isEnabled = isEnabled
    recognizer.touchDown = { handle(.touchDown) }
  }

  func handleUIGestureRecognizerAction(_ recognizer: TouchDownLongPress, context: Context) {
    let point = recognizer.location(in: nil)
    switch recognizer.state {
    case .began: handle(.began(point))
    case .changed: handle(.moved(point))
    case .ended: handle(.ended)
    case .cancelled, .failed: handle(.cancelled)
    default: break
    }
  }
}
#endif
