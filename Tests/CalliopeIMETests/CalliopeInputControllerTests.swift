import AppKit
import Testing
@testable import CalliopeIME

@Suite(.serialized)
@MainActor
struct CalliopeInputControllerTests {
    @Test
    func correctionMenuAcceptsDictionarySenderAndRefreshesCheckOnOpening() throws {
        _ = NSApplication.shared
        let defaults = UserDefaults.standard
        let saved = defaults.object(forKey: "CorrectTypos")
        defer {
            if let saved { defaults.set(saved, forKey: "CorrectTypos") }
            else { defaults.removeObject(forKey: "CorrectTypos") }
        }
        let controller = CalliopeInputController()
        for sender: Any? in [NSDictionary(), nil] {
            let before = defaults.object(forKey: "CorrectTypos") as? Bool ?? true
            let item = try #require(controller.menu().items.first { $0.title == "打ち間違いを直す" })
            #expect(item.state == (before ? .on : .off))
            _ = controller.perform(try #require(item.action), with: sender)
            #expect(defaults.bool(forKey: "CorrectTypos") == !before)
            let reopened = try #require(controller.menu().items.first { $0.title == item.title })
            #expect(reopened.state == (before ? .off : .on))
        }
    }
}
