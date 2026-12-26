import ArdiaDesign
import ArdiaLibrary
import Testing

@Suite struct SpaceSwitcherIconTests {
  @Test("Emoji spaces show their own emoji in the switcher")
  func emojiSpacesKeepTheirEmoji() {
    for emoji in ["🚀", "👨‍💻", "👨‍👩‍👧‍👦", "🏴", "🏴󠁧󠁢󠁥󠁮󠁧󠁿", "❤\u{fe0f}"] {
      let page = SpacePage(id: emoji, name: "Space", emoji: emoji, look: .defaultLook)
      #expect(page.switcherIcon(hasSymbol: { _ in false }) == .emoji(emoji))
    }
  }

  @Test("Symbol spaces show their symbol when available and fall back when missing")
  func symbolSpacesResolveOrFallBack() {
    let known = SpacePage(id: "work", name: "Work", symbol: "laptopcomputer", look: .defaultLook)
    #expect(known.switcherIcon(hasSymbol: { $0 == "laptopcomputer" }) == .symbol("laptopcomputer"))
    #expect(known.switcherIcon(hasSymbol: { _ in false }) == .symbol(SpacePage.fallbackSymbol))

    let fallback = SpacePage(id: "notes", name: "Notes", look: .defaultLook)
    #expect(fallback.switcherIcon(hasSymbol: { _ in true }) == .symbol("square.stack"))

    let empty = SpacePage(id: "empty", name: "Empty", symbol: "", emoji: "", look: .defaultLook)
    #expect(empty.switcherIcon(hasSymbol: { _ in true }) == .symbol("square.stack"))

    let whitespace = SpacePage(id: "ws", name: "Whitespace", symbol: " \n\t ", emoji: "  \n ", look: .defaultLook)
    #expect(whitespace.switcherIcon(hasSymbol: { _ in true }) == .symbol("square.stack"))

    let whitespaceEmojiWithSymbol = SpacePage(id: "ws-emoji", name: "Work", symbol: " briefcase.fill ", emoji: "   ", look: .defaultLook)
    #expect(whitespaceEmojiWithSymbol.switcherIcon(hasSymbol: { $0 == "briefcase.fill" }) == .symbol("briefcase.fill"))
  }
}
