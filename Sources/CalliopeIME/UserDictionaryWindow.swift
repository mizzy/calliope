import AppKit
import CalliopeCore

final class UserDictionaryWindow: NSWindowController, NSWindowDelegate, NSTableViewDataSource,
    NSTableViewDelegate {
    static let shared = UserDictionaryWindow(
        conversionServer: conversionServer, dictionaryPath: configuredUserDictionaryPath
    )

    private let server: ServerProcess
    private let dictionaryPath: String
    private var state = UserDictionaryWindowState()
    private let readingField = NSTextField()
    private let surfaceField = NSTextField()
    private let registerButton = NSButton(title: "登録", target: nil, action: nil)
    private let deleteButton = NSButton(title: "削除", target: nil, action: nil)
    private let messageLabel = NSTextField(wrappingLabelWithString: " ")
    private let table = NSTableView()
    private let emptyLabel = NSTextField(labelWithString: "まだ登録した語はありません。")
    private let countLabel = NSTextField(labelWithString: "0語")
    private let invalidLabel = NSTextField(wrappingLabelWithString: "")
    private let invalidSection = NSStackView()
    private let syncLabel = NSTextField(wrappingLabelWithString: "")
    private var refreshTimer: Timer?
    private var isRefreshing = false
    private var renderedEntries: [UserDictionaryEntry]?
    private var updatingTable = false
    private var hasOpened = false

    init(conversionServer: ServerProcess, dictionaryPath: String) {
        self.server = conversionServer
        self.dictionaryPath = dictionaryPath
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 640, height: 460),
            styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false
        )
        window.title = "ユーザー辞書"
        window.contentMinSize = NSSize(width: 520, height: 420)
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self
        buildInterface()
        configureFieldEditor()
        render()
    }

    required init?(coder: NSCoder) { nil }

    func open() {
        guard let window else { return }
        installMainMenu()
        if !window.isVisible { state.clearMessage() }
        if !hasOpened {
            window.center()
            hasOpened = true
        }
        NSApp.setActivationPolicy(.accessory)
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(readingField)
        reload()
        if refreshTimer == nil {
            let timer = Timer(timeInterval: 3, repeats: true) { [weak self] _ in self?.reload(background: true) }
            RunLoop.main.add(timer, forMode: .common)
            refreshTimer = timer
        }
    }

    func windowWillClose(_ notification: Notification) {
        refreshTimer?.invalidate()
        refreshTimer = nil
        // accessoryのままだとログアウトや再起動を妨げうるため、窓を閉じたら戻す。
        NSApp.setActivationPolicy(.prohibited)
    }

    func windowDidBecomeKey(_ notification: Notification) { reload(background: true) }

    private func configureFieldEditor() {
        guard let editor = window?.fieldEditor(true, for: nil) as? NSTextView else { return }
        // allowsUndoを設定すると欄を離れても履歴が残るため、AppKitに任せる。
        editor.isAutomaticQuoteSubstitutionEnabled = false
        editor.isAutomaticDashSubstitutionEnabled = false
        editor.isAutomaticTextReplacementEnabled = false
        editor.isAutomaticSpellingCorrectionEnabled = false
        editor.isAutomaticDataDetectionEnabled = false
        editor.isAutomaticLinkDetectionEnabled = false
        editor.smartInsertDeleteEnabled = false
        editor.inlinePredictionType = .no
    }

    private func buildInterface() {
        guard let content = window?.contentView else { return }
        for field in [readingField, surfaceField] {
            field.isAutomaticTextCompletionEnabled = false
            field.cell?.wraps = false
            field.cell?.isScrollable = true
            // 単一行モードは貼り付けた改行も除くため使わない。
            field.cell?.usesSingleLineMode = false
            field.heightAnchor.constraint(equalToConstant: field.intrinsicContentSize.height).isActive = true
        }
        messageLabel.maximumNumberOfLines = 3
        readingField.setAccessibilityLabel("読み")
        surfaceField.setAccessibilityLabel("表記")
        readingField.nextKeyView = surfaceField
        surfaceField.nextKeyView = registerButton
        registerButton.target = self
        registerButton.action = #selector(registerWord(_:))
        registerButton.keyEquivalent = "\r"
        registerButton.bezelStyle = .rounded
        deleteButton.target = self
        deleteButton.action = #selector(deleteWord(_:))
        deleteButton.bezelStyle = .rounded

        let readingGroup = fieldGroup(title: "読み", field: readingField)
        let surfaceGroup = fieldGroup(title: "表記", field: surfaceField)
        let inputRow = NSStackView(views: [readingGroup, surfaceGroup, registerButton])
        inputRow.orientation = .horizontal
        inputRow.alignment = .bottom
        inputRow.spacing = 12
        readingGroup.widthAnchor.constraint(equalTo: surfaceGroup.widthAnchor, multiplier: 0.65).isActive = true

        table.dataSource = self
        table.delegate = self
        table.usesAlternatingRowBackgroundColors = true
        table.allowsMultipleSelection = false
        table.allowsEmptySelection = true
        table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
        table.rowHeight = 24
        table.setAccessibilityLabel("登録した語")
        for (identifier, title, width) in [("reading", "読み", 180.0), ("surface", "表記", 400.0)] {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(identifier))
            column.title = title
            column.width = width
            column.minWidth = 100
            column.isEditable = false
            table.addTableColumn(column)
        }
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder
        let list = NSView()
        list.addSubview(scroll)
        list.addSubview(emptyLabel)
        scroll.translatesAutoresizingMaskIntoConstraints = false
        emptyLabel.translatesAutoresizingMaskIntoConstraints = false
        emptyLabel.textColor = .secondaryLabelColor
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: list.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: list.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: list.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: list.bottomAnchor),
            list.heightAnchor.constraint(greaterThanOrEqualToConstant: 140),
            emptyLabel.centerXAnchor.constraint(equalTo: list.centerXAnchor),
            emptyLabel.centerYAnchor.constraint(equalTo: list.centerYAnchor),
        ])
        list.setContentHuggingPriority(.defaultLow, for: .vertical)

        let footer = NSStackView(views: [countLabel, NSView(), deleteButton])
        footer.orientation = .horizontal
        footer.alignment = .centerY
        let pathLabel = NSTextField(labelWithString: userDictionaryDisplayPath(dictionaryPath, homeDirectory: NSHomeDirectory()))
        pathLabel.isSelectable = true
        pathLabel.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        pathLabel.textColor = .secondaryLabelColor
        pathLabel.lineBreakMode = .byTruncatingMiddle
        pathLabel.setAccessibilityLabel("ユーザー辞書の場所")
        invalidLabel.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        invalidLabel.textColor = .secondaryLabelColor
        invalidSection.orientation = .vertical
        invalidSection.alignment = .leading
        invalidSection.spacing = 4
        invalidSection.addArrangedSubview(invalidLabel)
        invalidSection.addArrangedSubview(pathLabel)
        invalidLabel.widthAnchor.constraint(equalTo: invalidSection.widthAnchor).isActive = true
        pathLabel.widthAnchor.constraint(equalTo: invalidSection.widthAnchor).isActive = true

        syncLabel.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        syncLabel.maximumNumberOfLines = 2
        syncLabel.setContentCompressionResistancePriority(.required, for: .vertical)
        let stack = NSStackView(views: [inputRow, messageLabel, list, footer, invalidSection, syncLabel])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 10
        stack.detachesHiddenViews = true
        stack.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -16),
            stack.topAnchor.constraint(equalTo: content.topAnchor, constant: 16),
            stack.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -16),
            messageLabel.heightAnchor.constraint(greaterThanOrEqualToConstant: 18),
        ])
        for view in [inputRow, messageLabel, list, footer, invalidSection, syncLabel] {
            view.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
        }
        messageLabel.setContentCompressionResistancePriority(.required, for: .vertical)
    }

    private func fieldGroup(title: String, field: NSTextField) -> NSStackView {
        let group = NSStackView(views: [NSTextField(labelWithString: title), field])
        group.orientation = .vertical
        group.alignment = .leading
        group.spacing = 4
        field.widthAnchor.constraint(equalTo: group.widthAnchor).isActive = true
        return group
    }

    private func installMainMenu() {
        guard NSApp.mainMenu == nil else { return }
        let menu = NSMenu()
        let edit = NSMenu(title: "編集")
        for (title, action, key) in [
            ("取り消す", Selector(("undo:")), "z"),
            ("カット", #selector(NSText.cut(_:)), "x"),
            ("コピー", #selector(NSText.copy(_:)), "c"),
            ("ペースト", #selector(NSText.paste(_:)), "v"),
            ("すべてを選択", #selector(NSText.selectAll(_:)), "a"),
        ] {
            edit.addItem(withTitle: title, action: action, keyEquivalent: key)
        }
        let editItem = NSMenuItem()
        editItem.submenu = edit
        menu.addItem(editItem)
        let windows = NSMenu(title: "ウインドウ")
        windows.addItem(withTitle: "閉じる", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        let windowItem = NSMenuItem()
        windowItem.submenu = windows
        menu.addItem(windowItem)
        NSApp.mainMenu = menu
    }

    private func reload(background: Bool = false) {
        guard !isRefreshing, !background || (window?.isVisible == true && !state.isSaving), state.begin(.list) else { return }
        isRefreshing = true
        if !background { render() }
        server.send(method: "list_user_words", params: EmptyParams(), timeout: 5) {
            [weak self] (result: Result<UserDictionaryReply, ServerError>) in
            guard let self else { return }
            self.isRefreshing = false
            if background {
                guard self.window?.isVisible == true else { return }
                self.refresh(result)
            } else {
                self.state.complete(result, operation: .list)
                self.render()
            }
        }
    }

    func refresh(_ result: Result<UserDictionaryReply, ServerError>) {
        state.refresh(result)
        render(background: true)
    }

    @objc private func registerWord(_ sender: Any?) {
        guard state.begin(.register) else { return }
        window?.makeFirstResponder(nil)
        // 未確定文字の確定が欄へ反映されてから値を読む。
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            let word = UserDictionaryEntry(reading: self.readingField.stringValue, surface: self.surfaceField.stringValue)
            self.render()
            self.send(.register, word: word)
        }
    }

    @objc private func deleteWord(_ sender: Any?) {
        guard let word = state.selection, state.begin(.delete) else { return }
        render()
        send(.delete, word: word)
    }

    private func send(_ operation: UserDictionaryWindowState.Operation, word: UserDictionaryEntry) {
        let method = operation == .register ? "register_user_word" : "delete_user_word"
        server.send(method: method, params: word, timeout: 5) {
            [weak self] (result: Result<UserDictionaryReply, ServerError>) in
            guard let self else { return }
            self.state.complete(result, operation: operation, word: word)
            if operation == .register, case .success = result {
                self.readingField.stringValue = ""
                self.surfaceField.stringValue = ""
            }
            self.render()
            if operation == .register, case .success = result,
               let selected = self.state.selection, let row = self.state.entries.firstIndex(of: selected) {
                self.table.scrollRowToVisible(row)
            }
        }
    }

    private func render(background: Bool = false) {
        let fieldsEnabled = !state.isRegistering
        for field in [readingField, surfaceField] where field.isEnabled != fieldsEnabled {
            field.isEnabled = fieldsEnabled
        }
        registerButton.isEnabled = !state.isSaving
        deleteButton.isEnabled = !state.isSaving && state.selection != nil
        let message = state.message?.text ?? " "
        if messageLabel.stringValue != message { messageLabel.stringValue = message }
        messageLabel.textColor = state.message?.isError == true ? .systemRed : .labelColor
        let count = "\(state.entries.count)語"
        if countLabel.stringValue != count { countLabel.stringValue = count }
        countLabel.isHidden = !state.hasLoadedEntries
        emptyLabel.isHidden = !state.hasLoadedEntries || !state.entries.isEmpty
        invalidSection.isHidden = state.invalidLineCount == 0
        let invalid = "読めない行が\(state.invalidLineCount)行あります。変換には使われません。"
        if invalidLabel.stringValue != invalid { invalidLabel.stringValue = invalid }
        let sync = userDictionarySyncMessage(state.sync)
        syncLabel.isHidden = sync == nil
        if syncLabel.stringValue != sync?.text ?? "" {
            syncLabel.stringValue = sync?.text ?? ""
            syncLabel.toolTip = sync?.text
        }
        syncLabel.textColor = sync?.isError == true ? .systemRed : .secondaryLabelColor
        updatingTable = true
        let scroll = table.enclosingScrollView
        let position = scroll?.contentView.bounds.origin
        let entriesChanged = renderedEntries != state.entries
        if entriesChanged {
            table.reloadData()
            renderedEntries = state.entries
        }
        if let selected = state.selection, let index = state.entries.firstIndex(of: selected) {
            if table.selectedRow != index { table.selectRowIndexes(IndexSet(integer: index), byExtendingSelection: false) }
        } else if table.selectedRow != -1 {
            table.deselectAll(nil)
        }
        if entriesChanged, let scroll, let position {
            scroll.contentView.scroll(to: position)
            scroll.reflectScrolledClipView(scroll.contentView)
        }
        updatingTable = false
        if !background, window?.isVisible == true, let announcement = state.takeAnnouncement() {
            NSAccessibility.post(element: messageLabel, notification: .announcementRequested, userInfo: [
                .announcement: announcement, .priority: NSAccessibilityPriorityLevel.medium.rawValue,
            ])
        }
        if !background, window?.isKeyWindow == true, let focus = state.takeFocus() {
            window?.makeFirstResponder(focus == .reading ? readingField : surfaceField)
        }
    }

    func numberOfRows(in tableView: NSTableView) -> Int { state.entries.count }

    func tableViewSelectionDidChange(_ notification: Notification) {
        guard !updatingTable else { return }
        state.selection = state.entries.indices.contains(table.selectedRow) ? state.entries[table.selectedRow] : nil
        deleteButton.isEnabled = !state.isSaving && state.selection != nil
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard state.entries.indices.contains(row), let tableColumn else { return nil }
        let identifier = tableColumn.identifier
        let cell: NSTableCellView
        if let reused = tableView.makeView(withIdentifier: identifier, owner: self) as? NSTableCellView {
            cell = reused
        } else {
            cell = NSTableCellView()
            cell.identifier = identifier
            let label = NSTextField(labelWithString: "")
            label.lineBreakMode = .byTruncatingTail
            label.maximumNumberOfLines = 1
            label.translatesAutoresizingMaskIntoConstraints = false
            cell.addSubview(label)
            cell.textField = label
            NSLayoutConstraint.activate([
                label.leadingAnchor.constraint(equalTo: cell.leadingAnchor, constant: 4),
                label.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -4),
                label.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
            ])
        }
        let entry = state.entries[row]
        let display = userDictionaryDisplayText(identifier.rawValue == "reading" ? entry.reading : entry.surface)
        let paragraphStyle = NSMutableParagraphStyle()
        paragraphStyle.lineBreakMode = .byTruncatingTail
        let text = NSMutableAttributedString(string: display.text, attributes: [
            .foregroundColor: NSColor.labelColor, .paragraphStyle: paragraphStyle,
        ])
        for range in display.spacePlaceholderRanges {
            text.addAttribute(.foregroundColor, value: NSColor.tertiaryLabelColor,
                              range: NSRange(location: range.lowerBound, length: range.count))
        }
        cell.textField?.attributedStringValue = text
        cell.toolTip = userDictionaryPreviewText(display.text, limit: 1_000)
        return cell
    }
}
