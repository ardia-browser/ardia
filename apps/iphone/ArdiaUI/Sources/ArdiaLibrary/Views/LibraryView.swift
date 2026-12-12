#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct LibraryView: View {
  let showsPicker: Bool
  @State private var section: LibrarySection
  @State private var path = NavigationPath()
  @State private var confirmingDeleteDownloads = false
  @State private var downloadsVersion = 0

  @Environment(AppModel.self) private var app
  @Environment(LibraryStore.self) private var store
  @Environment(\.dismiss) private var dismiss

  init(initial: LibrarySection, showsPicker: Bool) {
    _section = State(initialValue: initial)
    self.showsPicker = showsPicker
  }

  var body: some View {
    NavigationStack(path: $path) {
      Group {
        switch section {
        case .history: HistoryList()
        case .bookmarks: BookmarksList(parent: nil, title: nil)
        case .downloads: DownloadsList(version: downloadsVersion)
        }
      }
      .navigationTitle(section.title)
      .navigationBarTitleDisplayMode(.inline)
      .navigationDestination(for: BookmarkNode.self) { folder in
        BookmarksList(parent: folder.id, title: folder.displayTitle)
      }
      .toolbar {
        if showsPicker {
          ToolbarItem(placement: .principal) {
            Picker("Library", selection: $section) {
              ForEach(LibrarySection.allCases, id: \.self) { item in
                Image(systemName: item.systemImage)
                  .accessibilityLabel(item.title)
                  .tag(item)
              }
            }
            .pickerStyle(.segmented)
            .frame(width: 136)
          }
        }
        ToolbarItem(placement: .primaryAction) {
          Menu {
            if section == .downloads {
              Button("Delete All…", systemImage: "trash", role: .destructive) { confirmingDeleteDownloads = true }
            }
            Button("Clear Browsing Data", systemImage: "trash.circle") {
              app.send(.present(.settings(page: "clearData")))
            }
          } label: {
            Label("More", systemImage: "ellipsis")
          }
        }
        ToolbarItem(placement: .topBarTrailing) {
          Button("Done") { dismiss() }
        }
      }
      .confirmationDialog("Delete All Downloads?", isPresented: $confirmingDeleteDownloads, titleVisibility: .visible) {
        Button("Delete All", role: .destructive, action: deleteAllDownloads)
      } message: {
        Text("The files are removed from this iPhone.")
      }
    }
  }

  private func deleteAllDownloads() {
    let source = store.source
    Task {
      let all = (try? await source.downloads()) ?? []
      try? await source.removeDownloads(ids: all.map(\.id))
      downloadsVersion += 1
    }
  }
}

extension LibrarySection {
  var title: String {
    switch self {
    case .history: "History"
    case .bookmarks: "Bookmarks"
    case .downloads: "Downloads"
    }
  }

  var systemImage: String {
    switch self {
    case .history: "clock"
    case .bookmarks: "book"
    case .downloads: "arrow.down.circle"
    }
  }
}

struct LibraryListStyle: ViewModifier {
  func body(content: Content) -> some View {
    content
      .listStyle(.plain)
      .scrollContentBackground(.hidden)
      .contentMargins(.top, 8, for: .scrollContent)
      .scrollDismissesKeyboard(.immediately)
      .background(Color(.systemGroupedBackground))
  }
}

struct LibraryRowStyle: ViewModifier {
  func body(content: Content) -> some View {
    content
      .listRowBackground(Color(.secondarySystemGroupedBackground))
      .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 16))
      .alignmentGuide(.listRowSeparatorLeading) { _ in 32 }
  }
}

struct LibrarySectionHeader: View {
  let title: String

  var body: some View {
    Text(title)
      .font(.headline)
      .foregroundStyle(.secondary)
      .padding(.top, 24)
      .padding(.bottom, 8)
      .textCase(nil)
  }
}
#endif
