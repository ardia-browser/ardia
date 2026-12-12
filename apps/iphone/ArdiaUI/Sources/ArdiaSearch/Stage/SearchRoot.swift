import ArdiaDesign
import ArdiaShell
import SwiftUI

public struct SearchRoot: View {
  @Environment(AppModel.self) private var model

  public init() {}

  public var body: some View {
    if let session = model.shell.search {
      SearchStage(model: model, session: session)
        .id(session.anchor?.rawValue ?? "none")
    }
  }
}
