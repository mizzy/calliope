import AppKit
import Testing
import CalliopeCore
@testable import CalliopeIME

@Suite(.serialized)
@MainActor
struct CalliopeInputControllerTests {
    @Test
    func conversionSendsTheCurrentLearningPreference() throws {
        _ = NSApplication.shared
        let defaults = UserDefaults.standard
        let saved = defaults.object(forKey: "LearnConversions")
        defer {
            if let saved { defaults.set(saved, forKey: "LearnConversions") }
            else { defaults.removeObject(forKey: "LearnConversions") }
        }
        let controller = CalliopeInputController()
        var sent: [ConversionParams] = []
        controller.sendConversion = { params, _ in sent.append(params) }
        for enabled in [false, true, false] {
            defaults.set(enabled, forKey: "LearnConversions")
            controller.requestConversion(reading: "かな", segmentation: .automatic, context: "", alternatives: nil) { _ in }
            let params = try #require(sent.last)
            #expect(params.learning == enabled)
            let encoded = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(params)) as? [String: Any])
            #expect((encoded["learning"] as? Bool ?? false) == enabled)
        }
        #expect(sent.count == 3)
    }

    @Test
    func learningMenuDefaultsToOnAndCanClearWhileDisabled() throws {
        _ = NSApplication.shared
        let defaults = UserDefaults.standard
        let saved = defaults.object(forKey: "LearnConversions")
        defer {
            if let saved { defaults.set(saved, forKey: "LearnConversions") }
            else { defaults.removeObject(forKey: "LearnConversions") }
        }
        defaults.removeObject(forKey: "LearnConversions")
        let controller = CalliopeInputController()
        var clears = 0
        controller.onClearLearning = { clears += 1 }
        let item = try #require(controller.menu().items.first { $0.title == "変換を学習する" })
        #expect(item.state == .on)
        _ = controller.perform(try #require(item.action), with: NSDictionary())
        #expect(defaults.bool(forKey: "LearnConversions") == false)
        #expect(controller.menu().items.first { $0.title == item.title }?.state == .off)
        let clear = try #require(controller.menu().items.first { $0.title == "学習を消す" })
        #expect(clear.isEnabled)
        _ = controller.perform(try #require(clear.action), with: NSDictionary())
        #expect(clears == 1)
    }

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
