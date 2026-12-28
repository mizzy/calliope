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
        updateClient(result.update, client: client)
        if let effect = result.effect { perform(effect, client: client) }
        return result.handled
    }

    override func commitComposition(_ sender: Any!) {
        let update = session.commitComposition()
        updateCandidateWindow(update)
        guard let client = (sender as? IMKTextInput) ?? client() else { return }
        updateClient(update, client: client)
    }

    override func deactivateServer(_ sender: Any!) {
        commitComposition(sender)
        super.deactivateServer(sender)
    }

    override func candidates(_ sender: Any!) -> [Any]! {
        session.candidateSelection?.candidates ?? []
    }

    override func candidateSelected(_ candidateString: NSAttributedString!) {
        guard let candidateString, let client = client() else { return }
        if let update = session.selectCandidate(candidateString.string) {
            updateClient(update, client: client)
        }
    }

    override func candidateSelectionChanged(_ candidateString: NSAttributedString!) {
        guard let candidateString, let client = client() else { return }
        if let update = session.highlightCandidate(candidateString.string) {
            updateClient(update, client: client)
        }
    }

    private func updateClient(_ update: InputUpdate, client: IMKTextInput) {
        let replacementRange = NSRange(location: NSNotFound, length: 0)
        if let commit = update.commit {
            client.insertText(commit, replacementRange: replacementRange)
        }
        if update.refreshMarkedText {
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
        updateCandidateWindow(update)
    }

    private func updateCandidateWindow(_ update: InputUpdate) {
        guard session.candidateSelection != nil else {
            candidateWindow.hide()
            return
        }
        if update.candidateListChanged { candidateWindow.update() }
        candidateWindow.show(kIMKLocateCandidatesBelowHint)
        // update()やshow()の同期コールバックで選択が変わることがある。
        guard let selection = session.candidateSelection else {
            candidateWindow.hide()
            return
        }
        let identifier = candidateWindow.candidateStringIdentifier(selection.selectedCandidate)
        if !candidateWindow.selectCandidate(withIdentifier: identifier) {
            NSLog("Calliope: failed to select candidate identifier %ld", identifier)
        }
    }

    private func perform(_ effect: InputEffect, client: IMKTextInput) {
        switch effect {
        case .requestConversion(let id, let reading):
            // 2秒で読みの編集に戻す。待機中もEnterで確定でき、キー処理は応答を待たない。
            conversionServer.send(method: "convert", params: ConversionParams(reading: reading, limit: 10), timeout: 2) {
                [weak self] (response: Result<ConversionResult, ServerError>) in
                guard let self else { return }
                if let update = self.session.receiveConversion(id: id, result: response) {
                    // 応答時のフォーカス先ではなく、要求を出したclientへ反映する。
                    self.updateClient(update, client: client)
                }
            }
        }
    }
}
