import Cocoa
import Carbon
import InputMethodKit
import CalliopeCore
import os

@objc(CalliopeInputController)
class CalliopeInputController: IMKInputController {
    private let correctsTypos = { UserDefaults.standard.object(forKey: "CorrectTypos") as? Bool ?? true }
    var onClearLearning: () -> Void = {
        learningClear.clear()
    }
    var sendConversion: (ConversionParams, @escaping (Result<ConversionReply, ServerError>) -> Void) -> Void = { params, completion in
        conversionServer.send(method: "convert", params: params, timeout: 2, completion: completion)
    }
    private lazy var composition = ClientComposition(
        correctsTypos: correctsTypos, learnsConversions: { learnsConversions(defaults: .standard) },
        isSecureInput: { IsSecureEventInputEnabled() },
        onLearn: { params in
            conversionServer.send(method: "learn", params: params, timeout: 2) { (_: Result<EmptyResult, ServerError>) in }
        }, onForget: { params in
            conversionServer.send(method: "forget", params: params, timeout: 2) { (_: Result<EmptyResult, ServerError>) in }
        }, onMarkedRangeMoved: { offset in
            inputLogger.notice("event=marked_range_moved offset=\(offset, privacy: .public)")
        }
    ) { [weak self] state, entry in
        guard let self else { return }
        inputLogger.notice("event=composition_lost state=\(state, privacy: .public) entry=\(entry, privacy: .public)")
        candidateWindow.hide(ifOwnedBy: self)
    }

    override func menu() -> NSMenu! {
        let menu = NSMenu()
        let item = NSMenuItem(title: "ユーザー辞書…", action: #selector(openUserDictionary(_:)), keyEquivalent: "")
        item.target = self
        menu.addItem(item)
        let correction = NSMenuItem(title: "打ち間違いを直す", action: #selector(toggleCorrectTypos(_:)), keyEquivalent: "")
        correction.target = self
        correction.state = correctsTypos() ? .on : .off
        menu.addItem(correction)
        let learning = NSMenuItem(title: "変換を学習する", action: #selector(toggleLearnConversions(_:)), keyEquivalent: "")
        learning.target = self
        learning.state = learnsConversions(defaults: .standard) ? .on : .off
        menu.addItem(learning)
        let clear = NSMenuItem(title: "学習を消す", action: #selector(clearLearning(_:)), keyEquivalent: "")
        clear.target = self
        menu.addItem(clear)
        return menu
    }

    @objc private func toggleCorrectTypos(_ sender: Any?) {
        UserDefaults.standard.set(!correctsTypos(), forKey: "CorrectTypos")
    }

    @objc private func toggleLearnConversions(_ sender: Any?) {
        UserDefaults.standard.set(!learnsConversions(defaults: .standard), forKey: "LearnConversions")
    }

    @objc private func clearLearning(_ sender: Any?) {
        onClearLearning()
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
        let stateBefore = composition.stateKind
        let indexBefore = composition.candidateSelection?.index ?? -1
        let result = composition.handle(key, client: TextInputClient(input: client))
        let stateAfter = composition.stateKind
        let indexAfter = composition.candidateSelection?.index ?? -1
        let count = composition.candidateSelection?.candidates.count ?? 0
        inputLogger.debug("""
            event=key kind=\(kind, privacy: .public) state_before=\(stateBefore, privacy: .public) \
            state_after=\(stateAfter, privacy: .public) index_before=\(indexBefore, privacy: .public) \
            index_after=\(indexAfter, privacy: .public) count=\(count, privacy: .public) handled=\(result.handled, privacy: .public)
            """)
        updateCandidateWindow(client: client)
        if let effect = result.effect { perform(effect, client: client) }
        return result.handled
    }

    override func commitComposition(_ sender: Any!) {
        commitComposition(sender, fromDeactivation: false)
    }

    override func deactivateServer(_ sender: Any!) {
        commitComposition(sender, fromDeactivation: true)
        super.deactivateServer(sender)
    }

    private func commitComposition(_ sender: Any?, fromDeactivation: Bool) {
        candidateWindow.hide(ifOwnedBy: self)
        let textInput = (sender as? IMKTextInput) ?? client()
        let client = textInput.map { TextInputClient(input: $0) }
        if !composition.markedText.isEmpty {
            let hasMarkedText: String
            switch client?.markedTextState ?? .unknown {
            case .present: hasMarkedText = "true"
            case .absent: hasMarkedText = "false"
            case .unknown: hasMarkedText = "unknown"
            }
            inputLogger.notice("event=commit_requested has_marked_text=\(hasMarkedText, privacy: .public) from_deactivate=\(fromDeactivation, privacy: .public)")
        }
        composition.commitComposition(client: client)
    }

    override func inputControllerWillClose() {
        candidateWindow.hide(ifOwnedBy: self)
        super.inputControllerWillClose()
    }

    override func hidePalettes() {
        candidateWindow.hide(ifOwnedBy: self)
        super.hidePalettes()
    }

    private func updateCandidateWindow(client: IMKTextInput) {
        guard composition.candidateSelection != nil else {
            candidateWindow.hide(ifOwnedBy: self)
            return
        }
        var rect = NSRect.zero
        // インデックスは未確定領域からの相対位置。注目文節の先頭にそろえる。
        _ = client.attributes(forCharacterIndex: composition.focusedSegmentRange?.location ?? 0, lineHeightRectangle: &rect)
        if rect == .zero {
            rect = NSRect(origin: NSEvent.mouseLocation, size: NSSize(width: 1, height: 1))
        }
        let clientWindowLevel = Int(client.windowLevel())
        // クライアントへの問い合わせ中に状態が変わった場合も、現在の選択に従う。
        guard let selection = composition.candidateSelection else {
            candidateWindow.hide(ifOwnedBy: self)
            return
        }
        candidateWindow.owner = self
        candidateWindow.onSelect = { [weak self] index, generation in
            guard let self, candidateWindow.owner === self else { return }
            if self.composition.selectCandidate(at: index, generation: generation, client: TextInputClient(input: client)) != nil {
                self.updateCandidateWindow(client: client)
            }
        }
        candidateWindow.show(
            candidates: selection.candidates, selectedIndex: selection.index, transformRowCount: selection.transformRowCount,
            jisKeyboard: KBGetLayoutType(Int16(LMGetKbdType())) == kKeyboardJIS,
            generation: composition.candidateGeneration, near: rect,
            clientWindowLevel: clientWindowLevel, correctionDisplayText: selection.correctionDisplayText
        )
    }

    private func keyKind(_ key: Key) -> String {
        switch key {
        case .character: return "char"
        case .space: return "space"
        case .enter: return "enter"
        case .backspace: return "backspace"
        case .forget: return "control_backspace"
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
        case .requestConversion(let id, let reading, let segmentation, let context, let alternatives):
            // 2秒で初回は読みの編集、伸縮時は直前の選択に戻す。キー処理は応答を待たない。
            requestConversion(reading: reading, segmentation: segmentation, context: context, alternatives: alternatives) {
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
                // 応答時のフォーカス先ではなく、要求を出したclientへ反映する。
                let update = self.composition.receiveConversion(id: id, result: response, client: TextInputClient(input: client))
                let applied = update != nil
                let count = self.composition.candidateSelection?.candidates.count ?? 0
                if case .failure = response {
                    inputLogger.notice("event=conversion kind=failure applied=\(applied, privacy: .public) response_count=\(responseCount, privacy: .public) count=\(count, privacy: .public)")
                } else {
                    inputLogger.debug("""
                        event=conversion kind=success applied=\(applied, privacy: .public) \
                        response_count=\(responseCount, privacy: .public) count=\(count, privacy: .public)
                        """)
                }
                if applied {
                    self.updateCandidateWindow(client: client)
                }
            }
        }
    }

    func requestConversion(
        reading: String, segmentation: Segmentation, context: String, alternatives: ConversionAlternatives?,
        completion: @escaping (Result<ConversionReply, ServerError>) -> Void
    ) {
        sendConversion(ConversionParams(
            reading: reading, limit: 10, segmentation: segmentation, context: context,
            alternatives: alternatives, learning: learnsConversions(defaults: .standard)
        ), completion)
    }
}

private struct TextInputClient: CompositionClient {
    let input: IMKTextInput

    var markedTextState: MarkedTextState {
        MarkedTextState(range: input.markedRange(), selectedLocation: input.selectedRange().location)
    }

    func insertText(_ text: String) {
        input.insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
    }

    func setMarkedText(_ text: String, focusedSegmentRange: NSRange?) {
        let marked = NSMutableAttributedString(
            string: text,
            attributes: [.underlineStyle: NSUnderlineStyle.single.rawValue]
        )
        if let range = focusedSegmentRange {
            marked.addAttribute(.underlineStyle, value: NSUnderlineStyle.thick.rawValue, range: range)
        }
        input.setMarkedText(
            marked,
            selectionRange: NSRange(location: marked.length, length: 0),
            replacementRange: NSRange(location: NSNotFound, length: 0)
        )
    }
}
