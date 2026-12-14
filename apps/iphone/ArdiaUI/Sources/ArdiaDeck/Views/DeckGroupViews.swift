#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckGroupEditorAlert: ViewModifier {
  let deck: DeckModel

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var name = ""

  func body(content: Content) -> some View {
    content
      .alert(deck.groupEditor?.title ?? "", isPresented: shown, presenting: deck.groupEditor) { editor in
        TextField(TabGroupCopy.name, text: $name)
        Button(editor.confirm) {
          withAnimation(Motion.layout.animation(reduceMotion: reduceMotion)) { deck.commitGroupEditor(editor, name: name) }
        }
        Button(TabGroupCopy.cancel, role: .cancel) { deck.groupEditor = nil }
      }
      .onChange(of: deck.groupEditor) { _, editor in
        if let editor { name = editor.initialName }
      }
  }

  private var shown: Binding<Bool> {
    Binding(
      get: { deck.groupEditor != nil },
      set: { if !$0 { deck.groupEditor = nil } }
    )
  }
}
#endif
