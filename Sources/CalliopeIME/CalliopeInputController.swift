import Cocoa
import InputMethodKit
import CalliopeCore
import os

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
        let kind = keyKind(key)
        let stateBefore = session.stateKind
        let indexBefore = session.candidateSelection?.index ?? -1
        let result = session.handle(key)
        let stateAfter = session.stateKind
        let indexAfter = session.candidateSelection?.index ?? -1
        let count = session.candidateSelection?.candidates.count ?? 0
        candidateLogger.notice("""
            event=key kind=\(kind, privacy: .public) state_before=\(stateBefore, privacy: .public) \
            state_after=\(stateAfter, privacy: .public) index_before=\(indexBefore, privacy: .public) \
            index_after=\(indexAfter, privacy: .public) count=\(count, privacy: .public) handled=\(result.handled, privacy: .public)
            """)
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
        let index = candidateIndex(candidateString)
        candidateLogger.notice("event=candidateSelected index=\(index, privacy: .public)")
        guard let candidateString, let client = client() else { return }
        if let update = session.selectCandidate(candidateString.string) {
            updateClient(update, client: client)
        }
    }

    override func candidateSelectionChanged(_ candidateString: NSAttributedString!) {
        let index = candidateIndex(candidateString)
        let selectedIndex = session.candidateSelection?.index ?? -1
        candidateLogger.notice("event=candidateSelectionChanged index=\(index, privacy: .public) selected_index=\(selectedIndex, privacy: .public)")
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
            hideCandidateWindow()
            return
        }
        if update.candidateListChanged {
            candidateLogger.notice("event=window action=update")
            candidateWindow.update()
            candidateLogger.notice("event=window action=show")
            candidateWindow.show(kIMKLocateCandidatesBelowHint)
        }
        // パネル操作中の同期コールバックに備え、現在の選択を読み直す。
        guard let selection = session.candidateSelection else {
            hideCandidateWindow()
            return
        }
        let identifier = candidateWindow.candidateStringIdentifier(selection.selectedCandidate)
        candidateLogger.notice("event=window action=candidateStringIdentifier identifier=\(identifier, privacy: .public)")
        let selected = candidateWindow.selectCandidate(withIdentifier: identifier)
        candidateLogger.notice("event=window action=selectCandidate result=\(selected, privacy: .public)")
    }

    private func hideCandidateWindow() {
        candidateLogger.notice("event=window action=hide")
        candidateWindow.hide()
    }

    private func candidateIndex(_ candidateString: NSAttributedString?) -> Int {
        guard let candidateString else { return -1 }
        return session.candidateSelection?.candidates.firstIndex(of: candidateString.string) ?? -1
    }

    private func keyKind(_ key: Key) -> String {
        switch key {
        case .character: return "char"
        case .space: return "space"
        case .enter: return "enter"
        case .backspace: return "backspace"
        case .escape: return "escape"
        case .up: return "up"
        case .down: return "down"
        case .other: return "other"
        }
    }

    private func perform(_ effect: InputEffect, client: IMKTextInput) {
        switch effect {
        case .requestConversion(let id, let reading):
            // 2秒で読みの編集に戻す。待機中もEnterで確定でき、キー処理は応答を待たない。
            conversionServer.send(method: "convert", params: ConversionParams(reading: reading, limit: 10), timeout: 2) {
                [weak self] (response: Result<ConversionResult, ServerError>) in
                guard let self else { return }
                let kind: String
                let responseCount: Int
                switch response {
                case .success(let conversion):
                    kind = "success"
                    responseCount = conversion.candidates.count
                case .failure:
                    kind = "failure"
                    responseCount = 0
                }
                let update = self.session.receiveConversion(id: id, result: response)
                let applied = update != nil
                let count = self.session.candidateSelection?.candidates.count ?? 0
                candidateLogger.notice("""
                    event=conversion kind=\(kind, privacy: .public) applied=\(applied, privacy: .public) \
                    response_count=\(responseCount, privacy: .public) count=\(count, privacy: .public)
                    """)
                if let update {
                    // 応答時のフォーカス先ではなく、要求を出したclientへ反映する。
                    self.updateClient(update, client: client)
                }
            }
        }
    }
}
