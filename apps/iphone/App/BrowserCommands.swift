import ArdiaDeck
import ArdiaShell
import SwiftUI

struct BrowserCommands: Commands {
  let keys: BrowserKeyCommands

  var body: some Commands {
    CommandGroup(replacing: .newItem) {
      button(.newTab)
      button(.newIncognitoTab)
      button(.openLocation)
      button(.closeTab)
    }
    CommandGroup(after: .textEditing) {
      button(.find)
    }
    CommandGroup(replacing: .appSettings) {
      button(.settings)
    }
    CommandGroup(after: .toolbar) {
      button(.reload)
      button(.stop)
      button(keys.readerCommand)
      button(.zoomIn)
      button(.zoomOut)
      button(.actualSize)
      button(.showAllTabs)
    }
    CommandMenu("Bookmarks") {
      button(.addBookmark)
      button(.showLibrary(.bookmarks))
      button(.showLibrary(.readingList))
    }
    CommandMenu("History") {
      button(.back)
      button(.forward)
      button(.reopenClosedTab)
      button(.showLibrary(.history))
      button(.showLibrary(.downloads))
    }
    CommandGroup(after: .windowArrangement) {
      button(.nextTab)
      button(.previousTab)
      ForEach(BrowserKeyCommand.tabNumbers, id: \.self) { number in
        button(.showTab(number))
      }
    }
  }

  private func button(_ command: BrowserKeyCommand) -> some View {
    Button(command.title) { keys.perform(command) }
      .keyboardShortcut(command.key, modifiers: command.modifiers)
      .disabled(!keys.isEnabled(command))
  }
}
