#if os(iOS)
  import ArdiaDesign
  import SwiftUI

  public struct ShareSheetView: View {
    @Bindable var model: ShareSheetModel
    let icon: Image?

    public init(model: ShareSheetModel, icon: Image? = nil) {
      self.model = model
      self.icon = icon
    }

    public var body: some View {
      NavigationStack {
        content
          .navigationTitle(titleText)
          .navigationBarTitleDisplayMode(.inline)
          .modifier(ShareMacMenu(macs: model.macs, selection: $model.macId))
          .toolbar {
            ToolbarItem(placement: .cancellationAction) {
              Button(role: .close, action: model.cancel)
            }
            if model.phase == .ready, model.hasPage {
              ToolbarItem(placement: .primaryAction) {
                ShareMoreMenu(model: model)
              }
            }
          }
      }
      .sensoryFeedback(.success, trigger: model.completions)
      .sensoryFeedback(.error, trigger: model.failures)
      .sensoryFeedback(.selection, trigger: model.selections)
    }

    private var titleText: Text {
      switch model.title {
      case .app: Text("Ardia")
      case .anyMac: Text("Send to Mac")
      case .mac(let name): Text("Send to \(name)")
      }
    }

    @ViewBuilder
    private var content: some View {
      switch model.phase {
      case .loading:
        List {
          Section { SharePageHeader(item: .placeholder, icon: nil).redacted(reason: .placeholder) }
        }
      case .ready:
        if model.hasPage {
          ready
            .scrollEdgeEffectStyle(.soft, for: .bottom)
            .safeAreaBar(edge: .bottom) { ShareActionBar(model: model) }
        } else {
          unavailable
        }
      }
    }

    @ViewBuilder
    private var ready: some View {
      if model.isSearchable {
        list.searchable(text: $model.query, placement: .navigationBarDrawer(displayMode: .automatic), prompt: Text("Spaces"))
      } else {
        list
      }
    }

    private var list: some View {
      List {
        Section {
          if model.links.count > 1 {
            ForEach(model.links, id: \.self) { link in
              ShareLinkRow(link: link, isSelected: model.item.link == link) { model.choose(link) }
            }
          } else {
            SharePageHeader(item: model.item, icon: icon)
          }
        }
        if model.status == .notPaired {
          Section {
            Button {
              Task { await model.pairMac() }
            } label: {
              Label("Pair a Mac", systemImage: "laptopcomputer")
            }
          } footer: {
            noteFooter
          }
        } else if let mac = model.mac {
          Section {
            if model.spaces.isEmpty {
              ShareSpaceRow(name: mac.name, color: "neutral", isSelected: true) {
                Image(systemName: mac.symbol)
              } select: {}
            } else {
              ForEach(model.visibleSpaces) { space in
                ShareSpaceRow(name: space.name, color: space.color, isSelected: space.id == model.spaceId) {
                  ShareSpaceGlyph(space: space)
                } select: {
                  model.select(space)
                }
              }
            }
          } header: {
            if !model.spaces.isEmpty { Text("Spaces") }
          } footer: {
            noteFooter
          }
        }
      }
      .listSectionSpacing(.compact)
      .contentMargins(.top, Spacing.tight, for: .scrollContent)
      .allowsHitTesting(!model.isBusy)
    }

    @ViewBuilder
    private var noteFooter: some View {
      if let note = model.saveNote {
        Text(note.detail).foregroundStyle(.red)
      } else if let status = model.status, status != .notPaired {
        Text(ShareNote(status).detail)
      }
    }

    private var unavailable: some View {
      let note: ShareNote = if case .refused = model.item.content { .refused } else { .unsupported }
      return ContentUnavailableView {
        Label {
          Text(note.title)
        } icon: {
          Image(systemName: note.symbol)
        }
      } description: {
        Text(note.detail)
      }
    }
  }
#endif
