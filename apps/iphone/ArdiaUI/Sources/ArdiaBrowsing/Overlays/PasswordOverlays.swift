#if canImport(UIKit)
import ArdiaDesign
import ArdiaWeb
import SwiftUI

struct PasswordSaveBanner: View {
  let offer: SaveOffer
  let answer: (Bool?) -> Void

  @State private var drag: CGFloat = 0
  @Environment(\.haptics) private var haptics

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack(spacing: 10) {
        Image(systemName: "key.fill")
          .font(.system(size: 15, weight: .semibold))
          .foregroundStyle(.tint)
          .frame(width: 34, height: 34)
          .background(Circle().fill(.tint.opacity(0.14)))
          .accessibilityHidden(true)
        VStack(alignment: .leading, spacing: 1) {
          Text(offer.title).font(.system(size: 15, weight: .semibold))
          Text(offer.detail).font(.system(size: 13)).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
        }
        Spacer(minLength: 0)
        Button { answer(nil) } label: {
          Image(systemName: "xmark").font(.system(size: 12, weight: .bold)).foregroundStyle(.secondary).frame(width: 30, height: 30)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(String(localized: "Not Now"))
      }
      HStack(spacing: 8) {
        Button { answer(false) } label: {
          Text(offer.decline).font(.system(size: 13, weight: .medium)).padding(.horizontal, 12).frame(height: 32)
            .background(Capsule().fill(Color.secondary.opacity(0.16)))
        }
        .buttonStyle(.plain)
        Spacer(minLength: 0)
        Button {
          _ = haptics?.play(.commit)
          answer(true)
        } label: {
          Text(offer.confirm).font(.system(size: 14, weight: .semibold)).foregroundStyle(.white).padding(.horizontal, 16).frame(height: 32)
            .background(Capsule().fill(.tint))
        }
        .buttonStyle(.plain)
      }
    }
    .padding(EdgeInsets(top: 12, leading: 12, bottom: 12, trailing: 14))
    .glassEffect(.regular, in: .rect(cornerRadius: 22))
    .shadow(color: .black.opacity(0.14), radius: 18, y: 8)
    .frame(maxWidth: 396)
    .padding(.horizontal, 12)
    .offset(y: drag)
    .gesture(
      DragGesture()
        .onChanged { value in drag = value.translation.height < 0 ? value.translation.height : value.translation.height * 0.2 }
        .onEnded { value in
          if value.translation.height < -24 || value.velocity.height < -300 {
            answer(nil)
          } else {
            withAnimation(.easeOut(duration: 0.16)) { drag = 0 }
          }
        }
    )
    .accessibilityElement(children: .contain)
    .accessibilityAction(.escape) { answer(nil) }
  }
}

struct PasswordFillPill: View {
  let offer: LoginOffer
  let fill: (SavedLogin) -> Void
  let dismiss: () -> Void

  @State private var drag: CGFloat = 0

  var body: some View {
    Group {
      if offer.logins.count == 1, let only = offer.logins.first {
        Button { fill(only) } label: { label }
      } else {
        Menu {
          Section(offer.origin.host) {
            ForEach(offer.logins.prefix(LoginOffer.menuRows)) { login in
              Button { fill(login) } label: {
                Text(login.username.isEmpty ? String(localized: "No username") : login.username)
                if !login.profile.isEmpty { Text(login.profile) }
              }
            }
          }
        } label: { label }
      }
    }
    .buttonStyle(.glass)
    .buttonBorderShape(.capsule)
    .frame(minWidth: 112)
    .offset(y: max(drag, 0))
    .simultaneousGesture(
      DragGesture()
        .onChanged { drag = $0.translation.height }
        .onEnded { value in
          if value.translation.height > 18 || value.velocity.height > 280 { dismiss() } else { withAnimation(.easeOut(duration: 0.16)) { drag = 0 } }
        }
    )
  }

  private var label: some View {
    HStack(spacing: 6) {
      Image(systemName: "key.fill").font(.subheadline).imageScale(.small)
      Text(offer.title).font(.system(size: 15, weight: .medium)).lineLimit(1)
    }
    .padding(.vertical, 8)
    .padding(.horizontal, 14)
    .frame(minHeight: 40)
  }
}
#endif
