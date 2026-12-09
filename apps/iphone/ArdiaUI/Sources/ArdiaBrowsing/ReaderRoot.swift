import ArdiaDesign
import ArdiaShell
import SwiftUI

public struct ReaderRoot: View {
  let route: CoverRoute

  public init(route: CoverRoute) {
    self.route = route
  }

  public var body: some View {
    PlaceholderCover(route: route)
  }
}
