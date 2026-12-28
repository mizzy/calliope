import Cocoa
import InputMethodKit
import CalliopeCore

@objc(CalliopeInputController)
class CalliopeInputController: IMKInputController {
    private var session = InputSession()

    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event, event.type == .keyDown, let client = sender as? IMKTextInput else {
            return false
        }
        let key = Key(
            keyCode: event.keyCode,
            characters: event.characters,
            shift: event.modifierFlags.contains(.shift),
            commandLike: !event.modifierFlags.intersection([.command, .control, .option]).isEmpty
        )
        let result = session.handle(key)
        updateClient(result, client: client)
        return result.handled
    }

    override func commitComposition(_ sender: Any!) {
        let result = session.commitComposition()
        guard let client = (sender as? IMKTextInput) ?? client() else { return }
        updateClient(result, client: client)
    }

    override func deactivateServer(_ sender: Any!) {
        commitComposition(sender)
        super.deactivateServer(sender)
    }

    private func updateClient(_ result: KeyResult, client: IMKTextInput) {
        let replacementRange = NSRange(location: NSNotFound, length: 0)
        if let commit = result.commit {
            client.insertText(commit, replacementRange: replacementRange)
        }
        guard result.refreshMarkedText else { return }
        let marked = NSAttributedString(
            string: session.markedText,
            attributes: [.underlineStyle: NSUnderlineStyle.single.rawValue]
        )
        client.setMarkedText(
            marked,
            selectionRange: NSRange(location: marked.length, length: 0),
            replacementRange: replacementRange
        )
    }
}
