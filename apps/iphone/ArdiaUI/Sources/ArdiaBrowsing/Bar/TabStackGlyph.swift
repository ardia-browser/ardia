#if canImport(UIKit)
import ArdiaDesign
import SwiftUI

struct TabStackGlyph: View {
  struct Face: Identifiable, Hashable {
    let id: String
    let isPrivate: Bool
  }

  static let tileSize = CGSize(width: 20, height: 26)
  static let corner: CGFloat = 5

  let faces: [Face]
  let snapshots: (any TabSnapshotProviding)?

  var body: some View {
    ZStack {
      switch faces.count {
      case 0:
        RoundedRectangle(cornerRadius: Self.corner, style: .continuous)
          .strokeBorder(.secondary, lineWidth: 1.5)
          .frame(width: Self.tileSize.width, height: Self.tileSize.height)
      case 1:
        tile(faces[0]).rotationEffect(.degrees(-4))
      default:
        tile(faces[faces.count - 2]).rotationEffect(.degrees(-12)).offset(x: -4, y: 1)
        tile(faces[faces.count - 1]).rotationEffect(.degrees(6)).offset(x: 4, y: -1)
      }
    }
    .frame(width: BarInsets.control, height: BarInsets.control)
    .accessibilityHidden(true)
  }

  private func tile(_ face: Face) -> some View {
    let shape = RoundedRectangle(cornerRadius: Self.corner, style: .continuous)
    return ZStack {
      if let image = snapshots?.snapshot(for: face.id) {
        image.resizable().aspectRatio(contentMode: .fill)
      } else if face.isPrivate {
        Color(white: 0.16)
      } else {
        Color.white
      }
    }
    .frame(width: Self.tileSize.width, height: Self.tileSize.height, alignment: .top)
    .clipShape(shape)
    .overlay(shape.strokeBorder(.black.opacity(0.18), lineWidth: 0.5))
    .shadow(color: .black.opacity(0.18), radius: 1.5)
  }
}
#endif
