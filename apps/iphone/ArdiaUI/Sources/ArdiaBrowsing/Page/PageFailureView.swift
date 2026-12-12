#if canImport(UIKit)
import ArdiaWeb
import SwiftUI

struct PageFailureView: View {
  let failure: PageFailure
  let isRetrying: Bool
  let retry: () -> Void
  let visitAnyway: () -> Void

  @State private var showsDetails = false
  @State private var confirmsVisit = false

  var body: some View {
    VStack(spacing: 8) {
      Image(systemName: failure.symbol)
        .font(.system(size: 43.2 * 36 / 43.2))
        .foregroundStyle(.secondary)
        .frame(width: 36, height: 36)
        .padding(.bottom, 4)
        .accessibilityHidden(true)
      Text(failure.title)
        .font(.title3.weight(.semibold))
        .multilineTextAlignment(.center)
        .frame(maxWidth: 320)
        .accessibilityAddTraits(.isHeader)
      Text(failure.message)
        .font(.subheadline)
        .foregroundStyle(.secondary)
        .multilineTextAlignment(.center)
      Button(action: retry) {
        ZStack {
          Text(String(localized: "Try Again")).opacity(isRetrying ? 0 : 1)
          if isRetrying { ProgressView() }
        }
        .font(.body.weight(.semibold))
      }
      .buttonStyle(.bordered)
      .buttonBorderShape(.capsule)
      .controlSize(.large)
      .tint(.secondary)
      .foregroundStyle(.primary)
      .disabled(isRetrying)
      .padding(.top, 12)
      if failure.canVisitAnyway {
        if showsDetails {
          Text(PageFailure.untrustedDetails)
            .font(.footnote)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
            .padding(.top, 8)
          Button(String(localized: "Visit Website")) { confirmsVisit = true }
            .font(.body.weight(.semibold))
            .buttonStyle(.plain)
            .padding(.top, 16)
        } else {
          Button(String(localized: "Show Details")) { showsDetails = true }
            .font(.body.weight(.semibold))
            .buttonStyle(.plain)
            .padding(.top, 12)
        }
      }
    }
    .padding(.horizontal, 32)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color(uiColor: .systemBackground))
    .alert(String(localized: "Visit This Website?"), isPresented: $confirmsVisit) {
      Button(String(localized: "Cancel"), role: .cancel) {}
      Button(String(localized: "Visit Website"), role: .destructive, action: visitAnyway)
    } message: {
      Text(String(localized: "Its connection isn’t private, so information you send or see there could be read or changed by others."))
    }
    .onChange(of: failure) { showsDetails = false }
  }
}

#Preview("Certificate") {
  PageFailureView(
    failure: PageFailure.from(domain: NSURLErrorDomain, code: NSURLErrorServerCertificateHasBadDate, failingURL: URL(string: "https://expired.badssl.com/"), hasCertificate: true)
      ?? .crashed,
    isRetrying: false, retry: {}, visitAnyway: {}
  )
}

#Preview("Offline") {
  PageFailureView(
    failure: PageFailure.from(domain: NSURLErrorDomain, code: NSURLErrorNotConnectedToInternet, failingURL: nil, hasCertificate: false) ?? .crashed,
    isRetrying: true, retry: {}, visitAnyway: {}
  )
}
#endif
