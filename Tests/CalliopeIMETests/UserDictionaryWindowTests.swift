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

    private func waitUntil(_ condition: () -> Bool) async throws {
        for _ in 0..<250 {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(20))
        }
        try #require(condition())
    }

    private func withServer(
        script: String, _ test: (UserDictionaryWindow, TestWindow, URL) async throws -> Void
    ) async throws {
        _ = NSApplication.shared
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("calliope-window-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
        let server = ServerProcess(executableURL: URL(fileURLWithPath: "/bin/sh"), arguments: ["-c", script, "window-test", root.path], log: { _ in })
        let starts = AsyncStream<Void>.makeStream()
        server.start { starts.continuation.yield(()) }
        var iterator = starts.stream.makeAsyncIterator()
        _ = await iterator.next()
        let controller = UserDictionaryWindow(conversionServer: server, dictionaryPath: "/tmp/user.tsv")
        let original = try #require(controller.window)
        let window = TestWindow(contentRect: original.frame, styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = original.contentView
        controller.window = window
        window.delegate = controller
        do {
            try await test(controller, window, root)
        } catch {
            await server.stop()
            window.close()
            try? FileManager.default.removeItem(at: root)
            throw error
        }
        await server.stop()
        window.close()
        try FileManager.default.removeItem(at: root)
    }

    @Test
    func openingWhileKeyReloadIsPendingShowsTheListFailure() async throws {
        try await withServer(script: #"""
            root="$1"
            while IFS= read -r line; do
                id=$(printf '%s' "$line" | /usr/bin/sed -E 's/.*"id":([0-9]+).*/\1/')
                : > "$root/list-started"
                while [ ! -f "$root/release-list" ]; do /bin/sleep 0.02; done
                printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32004,"message":"辞書を読めません。"}}\n' "$id"
            done
            """#) { controller, window, root in
            window.key = true
            controller.windowDidBecomeKey(Notification(name: NSWindow.didBecomeKeyNotification, object: window))
            try await waitUntil { FileManager.default.fileExists(atPath: root.appendingPathComponent("list-started").path) }
            controller.reload()
            try Data().write(to: root.appendingPathComponent("release-list"))
            let fields = descendants(try #require(window.contentView)).compactMap { $0 as? NSTextField }
            try await waitUntil { fields.contains { $0.stringValue == "辞書を読めません。" } }
        }
    }

    @Test
    func returningAfterRegistrationAppliesPendingFocusBeforeTheListReply() async throws {
        try await withServer(script: #"""
            root="$1"
            while IFS= read -r line; do
                id=$(printf '%s' "$line" | /usr/bin/sed -E 's/.*"id":([0-9]+).*/\1/')
                case "$line" in
                    *register_user_word*)
                        : > "$root/register-started"
                        while [ ! -f "$root/release-register" ]; do /bin/sleep 0.02; done;;
                    *)
                        : > "$root/list-started"
                        while [ ! -f "$root/release-list" ]; do /bin/sleep 0.02; done;;
                esac
                printf '{"jsonrpc":"2.0","id":%s,"result":{"entries":[{"reading":"よみ","surface":"表記"}],"invalid_line_count":0}}\n' "$id"
            done
            """#) { controller, window, root in
            let views = descendants(try #require(window.contentView))
            let fields = views.compactMap { $0 as? NSTextField }
            let reading = try #require(fields.first { $0.accessibilityLabel() == "読み" })
            let surface = try #require(fields.first { $0.accessibilityLabel() == "表記" })
            let register = try #require(views.compactMap { $0 as? NSButton }.first { $0.title == "登録" })
            window.key = true
            reading.stringValue = "よみ"
            surface.stringValue = "表記"
            // performClickはメインループを止めてテストを途中終了させるため、actionを直接呼ぶ。
            _ = register.target?.perform(register.action, with: nil)
            try await waitUntil { FileManager.default.fileExists(atPath: root.appendingPathComponent("register-started").path) }
            window.key = false
            try Data().write(to: root.appendingPathComponent("release-register"))
            try await waitUntil { fields.contains { $0.stringValue.contains("を登録しました。") } }
            window.makeFirstResponder(surface)
            try #require(surface.currentEditor() != nil)
            controller.reload()
            try await waitUntil { FileManager.default.fileExists(atPath: root.appendingPathComponent("list-started").path) }
            window.key = true
            controller.windowDidBecomeKey(Notification(name: NSWindow.didBecomeKeyNotification, object: window))
            #expect(reading.currentEditor() != nil)
            #expect(surface.currentEditor() == nil)
        }
    }

    @Test
    func refreshPreservesEditingSelectionScrollMessageAndFocus() async throws {
        _ = NSApplication.shared
        let server = ServerProcess(executableURL: URL(fileURLWithPath: "/usr/bin/false"), log: { _ in })
        let controller = UserDictionaryWindow(conversionServer: server, dictionaryPath: "/tmp/user.tsv")
        let original = try #require(controller.window)
        let window = TestWindow(contentRect: original.frame, styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.key = true
        window.contentView = original.contentView
        controller.window = window
        window.delegate = controller
        let content = try #require(window.contentView)
        let views = descendants(content)
        let fields = views.compactMap { $0 as? NSTextField }
        let reading = try #require(fields.first { $0.accessibilityLabel() == "読み" })
        let surface = try #require(fields.first { $0.accessibilityLabel() == "表記" })
        let table = try #require(views.compactMap { $0 as? NSTableView }.first)
        let scroll = try #require(table.enclosingScrollView)
        let register = try #require(views.compactMap { $0 as? NSButton }.first { $0.title == "登録" })
        let entries = (0..<100).map { UserDictionaryEntry(reading: "あ", surface: "語\($0)") }
        controller.completeList(.success(.init(entries: entries, invalidLineCount: 0)))
        content.layoutSubtreeIfNeeded()
        reading.stringValue = "よみ"
        surface.stringValue = "表記"
        _ = register.target?.perform(register.action, with: nil)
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
            controller.completeList(.success(.init(entries: updated, invalidLineCount: 2, sync: sync)))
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
        controller.completeList(.success(.init(entries: entries, invalidLineCount: 0)))
        #expect(syncLabel.isHidden)
        window.close()
        await server.stop()
    }
}

@MainActor
private final class TestWindow: NSWindow {
    var key = false
    override var isKeyWindow: Bool { key }
    override var isVisible: Bool { true }
}
