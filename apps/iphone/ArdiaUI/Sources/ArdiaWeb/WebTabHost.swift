import ArdiaDesign
import SwiftUI

public struct WebTabHost: View {
  public let tabID: String

  public init(tabID: String) {
    self.tabID = tabID
  }

  public var body: some View {
    Rectangle()
      .fill(.background)
      .accessibilityLabel("Page")
  }
}
