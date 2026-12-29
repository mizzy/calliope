import Cocoa
import Carbon
import InputMethodKit
import CalliopeCore
import os

@objc(CalliopeInputController)
class CalliopeInputController: IMKInputController {
    private var session = InputSession()

    override func menu() -> NSMenu! {
        let menu = NSMenu()
        let item = NSMenuItem(title: "ユーザー辞書…", action: #selector(openUserDictionary(_:)), keyEquivalent: "")
        item.target = self
        menu.addItem(item)
        return menu
    }

    @objc private func openUserDictionary(_ sender: Any?) {
        UserDictionaryWindow.shared.open()
    }

    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event, event.type == .keyDown, let client = sender as? IMKTextInput else {
            return false
        }
        let key = Key(
            keyCode: event.keyCode,
            characters: event.characters,
            charactersIgnoringModifiers: event.charactersIgnoringModifiers,
            shift: event.modifierFlags.contains(.shift),
            control: event.modifierFlags.contains(.control),
            commandOrOption: !event.modifierFlags.intersection([.command, .option]).isEmpty
        )
        let kind = keyKind(key)
        let stateBefore = session.stateKind
        let indexBefore = session.candidateSelection?.index ?? -1
        let result = session.handle(key)
        let stateAfter = session.stateKind
        let indexAfter = session.candidateSelection?.index ?? -1
        let count = session.candidateSelection?.candidates.count ?? 0
        inputLogger.debug("""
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
        candidateWindow.hide(ifOwnedBy: self)
        guard let client = (sender as? IMKTextInput) ?? client() else { return }
        updateClient(update, client: client)
    }

    override func deactivateServer(_ sender: Any!) {
        commitComposition(sender)
        super.deactivateServer(sender)
    }

    override func inputControllerWillClose() {
        candidateWindow.hide(ifOwnedBy: self)
        super.inputControllerWillClose()
    }

    override func hidePalettes() {
        candidateWindow.hide(ifOwnedBy: self)
        super.hidePalettes()
    }

    private func updateClient(_ update: InputUpdate, client: IMKTextInput) {
        let replacementRange = NSRange(location: NSNotFound, length: 0)
        if let commit = update.commit {
            client.insertText(commit, replacementRange: replacementRange)
        }
        if update.refreshMarkedText {
            let marked = NSMutableAttributedString(
                string: session.markedText,
                attributes: [.underlineStyle: NSUnderlineStyle.single.rawValue]
            )
            if let range = session.focusedSegmentRange {
                marked.addAttribute(.underlineStyle, value: NSUnderlineStyle.thick.rawValue, range: range)
            }
            client.setMarkedText(
                marked,
                selectionRange: NSRange(location: marked.length, length: 0),
                replacementRange: replacementRange
            )
        }
        updateCandidateWindow(client: client)
    }

    private func updateCandidateWindow(client: IMKTextInput) {
        guard session.candidateSelection != nil else {
            candidateWindow.hide(ifOwnedBy: self)
            return
        }
        var rect = NSRect.zero
        // インデックスは未確定領域からの相対位置。注目文節の先頭にそろえる。
        _ = client.attributes(forCharacterIndex: session.focusedSegmentRange?.location ?? 0, lineHeightRectangle: &rect)
        if rect == .zero {
            rect = NSRect(origin: NSEvent.mouseLocation, size: NSSize(width: 1, height: 1))
        }
        let clientWindowLevel = Int(client.windowLevel())
        // クライアントへの問い合わせ中に状態が変わった場合も、現在の選択に従う。
        guard let selection = session.candidateSelection else {
            candidateWindow.hide(ifOwnedBy: self)
            return
        }
        candidateWindow.owner = self
        candidateWindow.onSelect = { [weak self] index, generation in
            guard let self, candidateWindow.owner === self else { return }
            if let update = self.session.selectCandidate(at: index, generation: generation) {
                self.updateClient(update, client: client)
            }
        }
        candidateWindow.show(
            candidates: selection.candidates, selectedIndex: selection.index, transformRowCount: selection.transformRowCount,
            jisKeyboard: KBGetLayoutType(Int16(LMGetKbdType())) == kKeyboardJIS,
            generation: session.candidateGeneration, near: rect,
            clientWindowLevel: clientWindowLevel
        )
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
        case .left(let shift): return shift ? "shift_left" : "left"
        case .right(let shift): return shift ? "shift_right" : "right"
        case .transform: return "transform"
        case .other: return "other"
        }
    }

    private func perform(_ effect: InputEffect, client: IMKTextInput) {
        switch effect {
        case .requestConversion(let id, let reading, let segmentation):
            // 2秒で初回は読みの編集、伸縮時は直前の選択に戻す。キー処理は応答を待たない。
            conversionServer.send(method: "convert", params: ConversionParams(
                reading: reading, limit: 10, segmentation: segmentation
            ), timeout: 2) {
                [weak self] (reply: Result<ConversionReply, ServerError>) in
                guard let self else { return }
                let response = reply.map { $0.result(isDrawableEmoji: emojiDrawability.isDrawable) }
                let responseCount: Int
                switch response {
                case .success(let conversion):
                    responseCount = conversion.segments.count
                case .failure:
                    responseCount = 0
                }
                let update = self.session.receiveConversion(id: id, result: response)
                let applied = update != nil
                let count = self.session.candidateSelection?.candidates.count ?? 0
                if case .failure = response {
                    inputLogger.notice("event=conversion kind=failure applied=\(applied, privacy: .public) response_count=\(responseCount, privacy: .public) count=\(count, privacy: .public)")
                } else {
                    inputLogger.debug("""
                        event=conversion kind=success applied=\(applied, privacy: .public) \
                        response_count=\(responseCount, privacy: .public) count=\(count, privacy: .public)
                        """)
                }
                if let update {
                    // 応答時のフォーカス先ではなく、要求を出したclientへ反映する。
                    self.updateClient(update, client: client)
                }
            }
        }
    }
}
