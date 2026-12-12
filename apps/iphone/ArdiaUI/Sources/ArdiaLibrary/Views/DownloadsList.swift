#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DownloadsList: View {
  let version: Int

  @Environment(LibraryStore.self) private var store
  @State private var items: [DownloadItem]?
  @State private var query = ""

  var body: some View {
    Group {
      if let items {
        let filtered = items.filter { query.isEmpty || $0.fileName.localizedStandardContains(query) }
        if filtered.isEmpty {
          if query.isEmpty {
            ContentUnavailableView("No Downloads", systemImage: "arrow.down.circle", description: Text("Files you download show up here."))
          } else {
            ContentUnavailableView("No Results", systemImage: "magnifyingglass", description: Text("Check the spelling or try a new search for “\(query)”."))
          }
        } else {
          List {
            ForEach(DownloadSection.group(filtered)) { section in
              Section {
                ForEach(section.items) { item in
                  DownloadRow(item: item, onCancel: { cancel(item) }, onRetry: { retry(item) }, onDelete: { delete([item.id]) })
                    .modifier(LibraryRowStyle())
                }
                .onDelete { offsets in delete(offsets.map { section.items[$0].id }) }
              } header: {
                if let title = section.title { LibrarySectionHeader(title: title) }
              }
            }
          }
          .modifier(LibraryListStyle())
        }
      } else {
        ProgressView("Loading…")
      }
    }
    .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search Downloads")
    .task(id: version) { await load() }
  }

  private func load() async {
    let result = (try? await store.source.downloads()) ?? []
    guard !Task.isCancelled else { return }
    items = result
  }

  private func cancel(_ item: DownloadItem) {
    let source = store.source
    Task {
      try? await source.cancelDownload(id: item.id)
      await load()
    }
  }

  private func retry(_ item: DownloadItem) {
    let source = store.source
    Task {
      try? await source.retryDownload(id: item.id)
      await load()
    }
  }

  private func delete(_ ids: [String]) {
    let source = store.source
    withAnimation { items?.removeAll { ids.contains($0.id) } }
    Task { try? await source.removeDownloads(ids: ids) }
  }
}

struct DownloadRow: View {
  let item: DownloadItem
  let onCancel: () -> Void
  let onRetry: () -> Void
  let onDelete: () -> Void

  var body: some View {
    HStack(spacing: Spacing.small) {
      Image(systemName: DownloadText.symbol(item))
        .font(.system(size: 22))
        .foregroundStyle(.secondary)
        .frame(width: 32)
        .accessibilityHidden(true)
      VStack(alignment: .leading, spacing: 4) {
        Text(item.fileName)
          .font(.body)
          .lineLimit(1)
          .truncationMode(.middle)
        if let progress = DownloadText.progress(item) {
          ProgressView(value: progress)
            .accessibilityHidden(true)
        }
        Text(DownloadText.detail(item))
          .font(.footnote)
          .foregroundStyle(item.state == .failed ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
          .monospacedDigit()
          .lineLimit(1)
      }
      Spacer(minLength: 0)
      switch item.state {
      case .running, .waiting:
        Button(action: onCancel) {
          Image(systemName: "xmark.circle.fill")
            .font(.system(size: 22))
            .foregroundStyle(.secondary)
            .frame(width: HitTarget.minimum, height: HitTarget.minimum)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Cancel Download")
      case .failed:
        Button(action: onRetry) {
          Image(systemName: "arrow.clockwise.circle.fill")
            .font(.system(size: 22))
            .foregroundStyle(.tint)
            .frame(width: HitTarget.minimum, height: HitTarget.minimum)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Retry Download")
      case .finished:
        EmptyView()
      }
    }
    .padding(.vertical, 8)
    .accessibilityElement(children: .combine)
    .contextMenu {
      if let url = item.fileURL, item.state == .finished {
        ShareLink(item: url) { Label("Share", systemImage: "square.and.arrow.up") }
        Divider()
      }
      Button("Delete", systemImage: "trash", role: .destructive, action: onDelete)
    }
  }
}
#endif
