#if os(iOS)
  import SwiftUI
  import UIKit

  struct ShareSpaceGlyph: View {
    let space: SystemSpace

    var body: some View {
      switch ShareTargets.glyph(for: space) {
      case .emoji(let emoji):
        Text(verbatim: emoji)
      case .symbol(let name) where UIImage(systemName: name) != nil:
        Image(systemName: name)
      case .symbol:
        Text(verbatim: ShareTargets.initial(of: space.name) ?? "").fontDesign(.rounded)
      case .initial(let letter):
        Text(verbatim: letter).fontDesign(.rounded)
      }
    }
  }
#endif
