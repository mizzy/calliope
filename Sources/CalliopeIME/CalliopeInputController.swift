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

    override func candidates(_ sender: Any!) -> [Any]! {
        session.candidateSelection?.candidates ?? []
    }

    override func candidateSelected(_ candidateString: NSAttributedString!) {
        guard let candidateString, let client = client() else { return }
        let result = session.selectCandidate(candidateString.string)
        if result.handled { updateClient(result, client: client) }
    }

    override func candidateSelectionChanged(_ candidateString: NSAttributedString!) {
        guard let candidateString, let client = client() else { return }
        let result = session.highlightCandidate(candidateString.string)
        if result.handled { updateClient(result, client: client) }
    }

    private func updateClient(_ result: KeyResult, client: IMKTextInput, refreshCandidates: Bool = false) {
        let replacementRange = NSRange(location: NSNotFound, length: 0)
        if let commit = result.commit {
            client.insertText(commit, replacementRange: replacementRange)
        }
        if result.refreshMarkedText {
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
        updateCandidateWindow(refreshCandidates: refreshCandidates)
        if let effect = result.effect { perform(effect, client: client) }
    }

    private func updateCandidateWindow(refreshCandidates: Bool) {
        guard let selection = session.candidateSelection else {
            candidateWindow.hide()
            return
        }
        if refreshCandidates { candidateWindow.update() }
        candidateWindow.show(kIMKLocateCandidatesBelowHint)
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
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    let result = self.session.receiveConversion(id: id, result: response)
                    guard result.handled else { return }
                    // 応答時のフォーカス先ではなく、要求を出したclientへ反映する。
                    self.updateClient(result, client: client, refreshCandidates: true)
                }
            }
        }
    }
}
