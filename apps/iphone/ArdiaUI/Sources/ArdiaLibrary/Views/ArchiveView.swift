#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI
import UIKit

struct ArchiveView: View {
  @Environment(AppModel.self) private var app
  @Environment(LibraryStore.self) private var store
  @Environment(\.dismiss) private var dismiss
  @State private var items: [ArchivedTab]?
  @State private var query = ""
  @State private var editMode: EditMode = .inactive
  @State private var confirmingDeleteAll = false

  var body: some View {
    NavigationStack {
      content
        .navigationTitle("Archive")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search Archive")
        .environment(\.editMode, $editMode)
        .toolbar {
          ToolbarItem(placement: .topBarLeading) {
            Button(editMode.isEditing ? "Finish Editing" : "Edit") {
              withAnimation { editMode = editMode.isEditing ? .inactive : .active }
            }
            .disabled(items?.isEmpty ?? true)
          }
          ToolbarItem(placement: .primaryAction) {
            Menu {
              Picker(selection: intervalBinding) {
                ForEach(ArchiveInterval.allCases) { interval in
                  if let symbol = interval.systemImage {
                    Label(interval.title, systemImage: symbol).tag(interval)
                  } else {
                    Text(interval.title).tag(interval)
                  }
                }
              } label: {
                Label("Archive Inactive Tabs", systemImage: "archivebox")
              }
              .pickerStyle(.menu)
              Divider()
              Button("Delete All…", systemImage: "trash", role: .destructive) { confirmingDeleteAll = true }
                .disabled(items?.isEmpty ?? true)
            } label: {
              Label("More", systemImage: "ellipsis")
            }
          }
          ToolbarItem(placement: .topBarTrailing) {
            Button("Done") { dismiss() }
          }
        }
        .confirmationDialog("Delete All Archived Tabs?", isPresented: $confirmingDeleteAll, titleVisibility: .visible) {
          Button("Delete All", role: .destructive, action: deleteAll)
        } message: {
          Text("This can’t be undone.")
        }
    }
    .task(id: query) { await load(debounced: !query.isEmpty) }
  }

  @ViewBuilder
  private var content: some View {
    if let items {
      let searching = !query.trimmingCharacters(in: .whitespaces).isEmpty
      if items.isEmpty {
        if searching {
          ContentUnavailableView("No Results", systemImage: "magnifyingglass", description: Text("Check the spelling or try a new search for “\(query)”."))
        } else {
          ContentUnavailableView("No Archived Tabs", systemImage: "archivebox.fill", description: Text("Closed and inactive tabs show up here."))
        }
      } else {
        List {
          ForEach(store.archiveSections(items, searching: searching)) { section in
            Section {
              ForEach(section.items) { tab in
                ArchiveRow(tab: tab, onOpen: { open(tab) }, onDelete: { delete([tab.id]) })
              }
              .onDelete { offsets in delete(offsets.map { section.items[$0].id }) }
            } header: {
              if !section.title.isEmpty { Text(section.title) }
            }
          }
        }
        .listStyle(.insetGrouped)
      }
    } else {
      ProgressView("Loading…")
    }
  }

  private var intervalBinding: Binding<ArchiveInterval> {
    Binding(get: { store.interval }, set: { store.setInterval($0) })
  }

  private func load(debounced: Bool) async {
    if debounced {
      do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
    }
    let result = (try? await store.source.archived(query: query)) ?? []
    guard !Task.isCancelled else { return }
    items = result
  }

  private func open(_ tab: ArchivedTab) {
    store.open(tab.url, app: app)
  }

  private func delete(_ ids: [String]) {
    let source = store.source
    withAnimation { items?.removeAll { ids.contains($0.id) } }
    Task { try? await source.deleteArchived(ids: ids) }
  }

  private func deleteAll() {
    let source = store.source
    withAnimation { items = [] }
    editMode = .inactive
    Task { try? await source.clearArchive() }
  }
}

struct ArchiveRow: View {
  let tab: ArchivedTab
  let onOpen: () -> Void
  let onDelete: () -> Void

  @Environment(AppModel.self) private var app

  var body: some View {
    Button(action: onOpen) {
      LinkRow(title: tab.displayTitle, url: tab.url) {
        Text(tab.host.isEmpty ? tab.url : tab.host)
      }
    }
    .buttonStyle(.plain)
    .listRowInsets(EdgeInsets(top: 5, leading: 14, bottom: 5, trailing: 14))
    .accessibilityHint("Reopens the tab.")
    .contextMenu {
      Button("Open", systemImage: "arrow.up.forward.square", action: onOpen)
      Button("Copy Link", systemImage: "link") { LibraryPasteboard.copy(tab.url, app: app) }
      if let url = URL(string: tab.url) {
        ShareLink(item: url) { Label("Share", systemImage: "square.and.arrow.up") }
      }
      Divider()
      Button("Delete", systemImage: "trash", role: .destructive, action: onDelete)
    }
  }
}

enum LibraryPasteboard {
  static func copy(_ url: String, app: AppModel) {
    guard let link = URL(string: url) else { return }
    UIPasteboard.general.url = link
    app.toasts.show(.copiedLink())
  }
}
#endif
