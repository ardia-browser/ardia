#if os(iOS)
import ArdiaDesign
import SwiftUI

struct SpaceIconPicker: View {
  let space: SpacePage
  let source: any LibrarySource
  let saved: @MainActor () async -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var query = ""
  @State private var saving = false
  @State private var failed = false

  var body: some View {
    NavigationStack {
      let choices = source.iconChoices(query: query)
      ScrollView {
        if failed { Text("Couldn’t save the icon. Try again.").textRole(.supporting) }
        if choices.isEmpty { Text("No matching icons").textRole(.supporting) }
        LazyVGrid(columns: [GridItem(.adaptive(minimum: HitTarget.minimum))]) {
          ForEach(choices, id: \.icon) { choice in
            Button { pick(choice.icon) } label: {
              Group {
                if choice.icon.hasPrefix("symbol:") {
                  Image(systemName: String(choice.icon.dropFirst("symbol:".count)))
                } else {
                  Text(choice.icon)
                }
              }
              .textRole(.label)
              .frame(width: HitTarget.minimum, height: HitTarget.minimum)
              .contentShape(.rect)
            }
            .buttonStyle(.ardiaGlyphOnGlass)
            .accessibilityLabel(Text(choice.title))
          }
        }
        .padding(.horizontal, Spacing.page)
      }
      .navigationTitle(space.name)
      .navigationBarTitleDisplayMode(.inline)
      .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search emoji and symbols")
      .toolbar {
        ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
        ToolbarItem(placement: .primaryAction) { Button("Remove Icon") { pick(nil) } }
      }
      .disabled(saving)
      .interactiveDismissDisabled(saving)
    }
  }

  private func pick(_ icon: String?) {
    guard !saving else { return }
    saving = true
    Task {
      if await source.setSpaceIcon(id: space.id, icon: icon) { await saved() }
      else { failed = true }
      saving = false
    }
  }
}
#endif
