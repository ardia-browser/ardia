import Foundation
import Testing
@testable import ArdiaSettings

@Suite struct RustCrateNoticesTests {
  @Test func bundledNoticesListTheCoreCrates() throws {
    let notices = try RustCrateNotices.core.get()
    let names = Set(notices.crates.map(\.name))
    #expect(names.isSuperset(of: ["aes-gcm", "hkdf", "rusqlite", "uniffi", "std"]))
    #expect(Set(notices.crates.map(\.id)).count == notices.crates.count)
    #expect(!names.contains("ardia-mobile"))
  }

  @Test func everyCrateHasALicenseAndItsTexts() throws {
    let notices = try RustCrateNotices.core.get()
    for crate in notices.crates {
      #expect(!crate.license.isEmpty, "\(crate.id)")
      #expect(!crate.texts.isEmpty, "\(crate.id)")
      #expect(notices.texts(for: crate).count == crate.texts.count, "\(crate.id)")
      #expect(crate.source.isEmpty || crate.source.hasPrefix("https://"), "\(crate.id)")
    }
    #expect(notices.texts.allSatisfy { !$0.file.isEmpty && !$0.text.isEmpty })
  }

  @Test func everyTextBelongsToACrate() throws {
    let notices = try RustCrateNotices.core.get()
    let used = Set(notices.crates.flatMap(\.texts))
    #expect(used == Set(1...notices.texts.count))
  }

  @Test func textsOutsideTheListAreDropped() throws {
    let json = Data(#"{"crates":[{"name":"a","version":"1.0.0","license":"MIT","source":"","texts":[0,1,2]}],"texts":[{"file":"LICENSE","text":"MIT"}]}"#.utf8)
    let notices = try JSONDecoder().decode(RustCrateNotices.self, from: json)
    #expect(notices.texts(for: notices.crates[0]) == [RustCrateNotices.LicenseText(file: "LICENSE", text: "MIT")])
  }

  @Test func phononNoticesCoverItsCratesWithEveryText() throws {
    let notices = try RustCrateNotices.phonon.get()
    #expect(Set(notices.crates.map(\.name)).isSuperset(of: ["ptts", "tokenizers", "std"]))
    #expect(Set(notices.crates.map(\.id)).count == notices.crates.count)
    for crate in notices.crates {
      #expect(!crate.texts.isEmpty && notices.texts(for: crate).count == crate.texts.count, "\(crate.id)")
    }
  }
}
