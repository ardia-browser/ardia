#if os(iOS)
  import ArdiaDesign
  import SwiftUI

  struct ShareActionBar: View {
    let model: ShareSheetModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
      Button {
        Task { await act() }
      } label: {
        ZStack {
          if let done = model.done {
            Label {
              Text(doneTitle(done))
            } icon: {
              doneIcon(done)
            }
            .transition(contentTransition)
          } else {
            Text(title)
              .lineLimit(2)
              .multilineTextAlignment(.center)
              .transition(contentTransition)
          }
        }
        .font(.headline)
        .frame(maxWidth: .infinity, minHeight: 50)
        .foregroundStyle(labelColor)
      }
      .buttonStyle(.glassProminent)
      .dynamicTypeSize(...DynamicTypeSize.accessibility2)
      .tint(tint)
      .allowsHitTesting(!model.isBusy)
      .animation(reduceMotion ? .easeOut(duration: 0.15) : .snappy(duration: 0.3), value: model.done)
      .padding(.horizontal, 20)
      .padding(.bottom, 8)
    }

    private var contentTransition: AnyTransition {
      reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.85)).combined(with: AnyTransition(.blurReplace))
    }

    private var title: LocalizedStringResource {
      if model.status == .notPaired { return "Open in Ardia" }
      if let space = model.space { return "Send to \(space.name)" }
      if let mac = model.mac { return "Send to \(mac.name)" }
      return "Open in Ardia"
    }

    private func doneTitle(_ row: ShareSheetModel.Row) -> LocalizedStringResource {
      switch row {
      case .space, .mac: model.status == nil ? "Sending" : "Queued"
      case .phone: "Added"
      case .open, .pair: "Opens in Ardia"
      }
    }

    @ViewBuilder
    private func doneIcon(_ row: ShareSheetModel.Row) -> some View {
      switch row {
      case .space, .mac:
        Image(systemName: "paperplane.fill")
          .transition(reduceMotion ? .opacity : .offset(x: -14, y: 14).combined(with: .opacity))
      case .phone, .open, .pair:
        Image(systemName: "checkmark")
          .fontWeight(.bold)
          .transition(.symbolEffect(.drawOn))
      }
    }

    private var ink: SwatchInk? {
      guard model.status != .notPaired, let space = model.space else { return nil }
      return SpaceSwatch.ink(for: space.color)
    }

    private var tint: Color? {
      ink.map { RGBA($0.fill).color }
    }

    private var labelColor: Color {
      ink.map { RGBA($0.label).color } ?? .white
    }

    private func act() async {
      if model.canSendToMac {
        await model.send()
      } else {
        await model.openInArdia()
      }
    }
  }
#endif
