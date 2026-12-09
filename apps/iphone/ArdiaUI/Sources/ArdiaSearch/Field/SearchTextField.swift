import SwiftUI

nonisolated enum SearchFieldCopy {
  static let placeholder = "Search or enter website"
  static let label = "Search or Enter Address"
}

struct SearchFieldActions {
  var change: (String, Bool) -> Void
  var submit: () -> Void
  var escape: () -> Void
  var arrow: (Bool) -> Void
}

#if canImport(UIKit)
import UIKit

struct SearchTextField: UIViewRepresentable {
  let text: String
  let completion: String
  let wantsFocus: Bool
  let selectsAllOnFocus: Bool
  let selectAllToken: Int
  let fontSize: CGFloat
  let incognito: Bool
  let accent: Color
  let actions: SearchFieldActions

  func makeCoordinator() -> Coordinator { Coordinator(actions: actions) }

  func makeUIView(context: Context) -> CompletingTextField {
    let field = CompletingTextField()
    field.delegate = context.coordinator
    field.keyboardType = .webSearch
    field.returnKeyType = .go
    field.enablesReturnKeyAutomatically = true
    field.autocapitalizationType = .none
    field.autocorrectionType = .no
    field.spellCheckingType = .no
    field.smartQuotesType = .no
    field.smartDashesType = .no
    field.smartInsertDeleteType = .no
    field.textContentType = .URL
    field.clearButtonMode = .never
    field.adjustsFontForContentSizeCategory = false
    field.accessibilityLabel = SearchFieldCopy.label
    field.setContentHuggingPriority(.defaultLow, for: .horizontal)
    field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    field.addTarget(context.coordinator, action: #selector(Coordinator.editingChanged(_:)), for: .editingChanged)
    field.text = text
    context.coordinator.typed = text
    return field
  }

  func updateUIView(_ field: CompletingTextField, context: Context) {
    let coordinator = context.coordinator
    coordinator.actions = actions
    coordinator.selectsAllOnFocus = selectsAllOnFocus
    field.onEscape = actions.escape
    field.onArrow = actions.arrow
    let font = UIFont.systemFont(ofSize: fontSize, weight: .medium)
    if field.font != font { field.font = font }
    field.keyboardAppearance = incognito ? .dark : .default
    field.tintColor = UIColor(accent)
    field.textColor = .label
    field.attributedPlaceholder = NSAttributedString(
      string: SearchFieldCopy.placeholder,
      attributes: [.foregroundColor: UIColor.tertiaryLabel, .font: font]
    )
    guard field.markedTextRange == nil else { return }
    if text != coordinator.typed {
      coordinator.typed = text
      field.text = text
    }
    if selectAllToken != coordinator.selectAllToken {
      coordinator.selectAllToken = selectAllToken
      Task { @MainActor in field.selectAll(nil) }
    }
    let shown = field.text ?? ""
    let wanted = completion.isEmpty || !field.isFirstResponder ? coordinator.typed : coordinator.typed + completion
    if shown != wanted {
      field.text = wanted
      if !completion.isEmpty, let start = field.position(from: field.beginningOfDocument, offset: coordinator.typed.utf16.count) {
        field.selectedTextRange = field.textRange(from: start, to: field.endOfDocument)
      }
    }
    field.wantsFocus = wantsFocus
    if wantsFocus, !field.isFirstResponder {
      Task { @MainActor in
        if field.window != nil { field.becomeFirstResponder() }
      }
    } else if !wantsFocus, field.isFirstResponder {
      field.resignFirstResponder()
    }
  }

  final class Coordinator: NSObject, UITextFieldDelegate {
    var actions: SearchFieldActions
    var typed = ""
    var selectsAllOnFocus = false
    var selectAllToken = 0
    private var selectedAllOnce = false

    init(actions: SearchFieldActions) {
      self.actions = actions
    }

    @objc func editingChanged(_ field: UITextField) {
      let next = field.text ?? ""
      let deletion = next.count <= typed.count && typed.hasPrefix(next)
      typed = next
      actions.change(next, deletion || field.markedTextRange != nil)
    }

    func textFieldDidBeginEditing(_ field: UITextField) {
      guard selectsAllOnFocus, !selectedAllOnce, !(field.text ?? "").isEmpty else { return }
      selectedAllOnce = true
      Task { @MainActor in field.selectAll(nil) }
    }

    func textFieldShouldReturn(_ field: UITextField) -> Bool {
      actions.submit()
      return false
    }
  }
}

final class CompletingTextField: UITextField {
  var onEscape: (() -> Void)?
  var onArrow: ((Bool) -> Void)?
  var wantsFocus = false

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if wantsFocus, window != nil, !isFirstResponder { becomeFirstResponder() }
  }

  override var keyCommands: [UIKeyCommand]? {
    let commands = [
      UIKeyCommand(input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(escapePressed)),
      UIKeyCommand(input: UIKeyCommand.inputUpArrow, modifierFlags: [], action: #selector(upPressed)),
      UIKeyCommand(input: UIKeyCommand.inputDownArrow, modifierFlags: [], action: #selector(downPressed)),
      UIKeyCommand(title: "Select Address", action: #selector(selectAddress), input: "l", modifierFlags: .command),
    ]
    for command in commands { command.wantsPriorityOverSystemBehavior = true }
    return commands
  }

  @objc private func escapePressed() { onEscape?() }
  @objc private func upPressed() { onArrow?(true) }
  @objc private func downPressed() { onArrow?(false) }
  @objc private func selectAddress() { selectAll(nil) }
}
#else
struct SearchTextField: View {
  let text: String
  let completion: String
  let wantsFocus: Bool
  let selectsAllOnFocus: Bool
  let selectAllToken: Int
  let fontSize: CGFloat
  let incognito: Bool
  let accent: Color
  let actions: SearchFieldActions

  var body: some View {
    TextField(SearchFieldCopy.placeholder, text: Binding(get: { text }, set: { actions.change($0, $0.count < text.count) }))
      .font(.system(size: fontSize, weight: .medium))
      .textFieldStyle(.plain)
      .onSubmit(actions.submit)
      .accessibilityLabel(SearchFieldCopy.label)
  }
}
#endif
