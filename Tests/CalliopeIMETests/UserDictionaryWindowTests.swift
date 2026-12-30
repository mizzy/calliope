import AppKit
import CalliopeCore
import Testing
@testable import CalliopeIME

@Suite(.serialized)
@MainActor
struct UserDictionaryWindowTests {
    private func descendants(_ view: NSView) -> [NSView] {
        [view] + view.subviews.flatMap(descendants)
    }

    @Test
    func refreshPreservesEditingSelectionScrollMessageAndFocus() async throws {
        _ = NSApplication.shared
        let server = ServerProcess(executableURL: URL(fileURLWithPath: "/usr/bin/false"), log: { _ in })
        let controller = UserDictionaryWindow(conversionServer: server, dictionaryPath: "/tmp/user.tsv")
        let window = try #require(controller.window)
        let content = try #require(window.contentView)
        let views = descendants(content)
        let fields = views.compactMap { $0 as? NSTextField }
        let reading = try #require(fields.first { $0.accessibilityLabel() == "読み" })
        let surface = try #require(fields.first { $0.accessibilityLabel() == "表記" })
        let table = try #require(views.compactMap { $0 as? NSTableView }.first)
        let scroll = try #require(table.enclosingScrollView)
        let register = try #require(views.compactMap { $0 as? NSButton }.first { $0.title == "登録" })
        let entries = (0..<100).map { UserDictionaryEntry(reading: "あ", surface: "語\($0)") }
        controller.refresh(.success(.init(entries: entries, invalidLineCount: 0)))
        content.layoutSubtreeIfNeeded()
        reading.stringValue = "よみ"
        surface.stringValue = "表記"
        register.performClick(nil)
        for _ in 0..<100 {
            if fields.contains(where: { $0.stringValue.contains("応答がありませんでした") }) { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        let message = try #require(fields.first { $0.stringValue.contains("応答がありませんでした") })
        let messageText = message.stringValue
        table.selectRowIndexes(IndexSet(integer: 40), byExtendingSelection: false)
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 500))
        scroll.reflectScrolledClipView(scroll.contentView)
        window.makeFirstResponder(surface)
        let editor = try #require(window.firstResponder as? NSTextView)
        editor.setMarkedText("入力中", selectedRange: NSRange(location: 1, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
        let text = editor.string
        let selection = editor.selectedRange()
        let marked = editor.markedRange()
        let position = scroll.contentView.bounds.origin
        let sync = UserDictionarySyncState(running: true, last: nil)
        for updated in [entries, entries + [.init(reading: "い", surface: "伊")], entries] {
            controller.refresh(.success(.init(entries: updated, invalidLineCount: 2, sync: sync)))
            content.layoutSubtreeIfNeeded()
            #expect(reading.stringValue == "よみ")
            #expect(editor.string == text)
            #expect(editor.selectedRange() == selection)
            #expect(editor.markedRange() == marked)
            #expect(window.firstResponder === editor)
            #expect(table.selectedRow == 40)
            #expect(scroll.contentView.bounds.origin == position)
            #expect(message.stringValue == messageText)
        }
        let syncLabel = try #require(fields.first { $0.stringValue == "同期しています…" })
        #expect(syncLabel.maximumNumberOfLines == 2)
        #expect(syncLabel.toolTip == "同期しています…")
        controller.refresh(.success(.init(entries: entries, invalidLineCount: 0)))
        #expect(syncLabel.isHidden)
        window.close()
        await server.stop()
    }
}
