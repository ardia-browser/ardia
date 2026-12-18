#if os(iOS)
  import SwiftUI

  struct ShareMoreMenu: View {
    let model: ShareSheetModel

    var body: some View {
      Menu {
        if model.canSendToMac {
          Button("Open in Ardia", systemImage: "arrow.up.forward.app") {
            Task { await model.openInArdia() }
          }
        }
        if model.phoneSpaces.count > 1 {
          Menu("Add to iPhone", systemImage: "iphone") {
            ForEach(model.phoneSpaces) { space in
              Button(space.name) {
                Task { await model.addToPhone(space) }
              }
            }
          }
        } else {
          Button("Add to iPhone", systemImage: "iphone") {
            Task { await model.addToPhone(model.phoneSpaces.first) }
          }
        }
      } label: {
        Label("More", systemImage: "ellipsis")
      }
      .menuOrder(.fixed)
      .disabled(model.isBusy)
    }
  }
#endif
