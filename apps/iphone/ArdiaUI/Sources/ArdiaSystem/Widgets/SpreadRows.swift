#if os(iOS)
  import SwiftUI

  struct SpreadRows<Header: View, Row: View>: View {
    let count: Int
    let slots: Int
    @ViewBuilder let header: () -> Header
    @ViewBuilder let row: (Int) -> Row

    var body: some View {
      VStack(alignment: .leading, spacing: 0) {
        header()
        ForEach(0..<max(slots, count), id: \.self) { index in
          Spacer(minLength: 4)
          if index < count {
            row(index)
          } else if count > 0 {
            row(0).hidden().accessibilityHidden(true)
          }
        }
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
  }
#endif
