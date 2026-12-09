import ArdiaDesign
import ArdiaShell
import SwiftUI

public struct PageMenuRoot: View {
  let route: SheetRoute

  public init(route: SheetRoute) {
    self.route = route
  }

  public var body: some View {
    PlaceholderSheet(route: route)
  }
}
