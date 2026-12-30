import Foundation
import Testing
@testable import CalliopeCore

struct UserDictionaryFieldUndoHistoryTests {
    private final class Value { var text = "入力した語" }

    @Test
    func clearingHistoryDropsUndoForBothFieldEditors() {
        let reading = UndoManager()
        let surface = UndoManager()
        let value = Value()
        reading.registerUndo(withTarget: value) { $0.text = "読みの古い値" }
        surface.registerUndo(withTarget: value) { $0.text = "表記の古い値" }
        let history = UserDictionaryFieldUndoHistory()
        history.remember(reading)
        history.remember(surface)
        history.remember(reading)
        #expect(reading.canUndo && surface.canUndo)
        history.clear()
        #expect(!reading.canUndo && !surface.canUndo)
        #expect(value.text == "入力した語")
        reading.registerUndo(withTarget: value) { $0.text = "登録後の古い値" }
        history.remember(reading)
        history.clear()
        #expect(!reading.canUndo)
    }

    @Test
    func clearingAlsoDropsRedoAndAcceptsAbsentManagers() {
        let manager = UndoManager()
        manager.groupsByEvent = false
        let value = Value()
        manager.beginUndoGrouping()
        manager.registerUndo(withTarget: value) { target in
            manager.registerUndo(withTarget: target) { $0.text = "再実行" }
            target.text = "古い値"
        }
        manager.endUndoGrouping()
        manager.undo()
        #expect(manager.canRedo)
        let history = UserDictionaryFieldUndoHistory()
        history.remember(nil)
        history.remember(manager)
        history.clear()
        #expect(!manager.canUndo && !manager.canRedo)
    }
}
