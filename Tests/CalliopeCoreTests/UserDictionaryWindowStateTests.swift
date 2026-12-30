import Foundation
import Testing
@testable import CalliopeCore

struct UserDictionaryWindowStateTests {
    private let word = UserDictionaryEntry(reading: "みっじー", surface: "mizzy")
    private let other = UserDictionaryEntry(reading: "さとう", surface: "左藤")

    private func reply(_ entries: [UserDictionaryEntry], invalid: Int = 0) -> UserDictionaryReply {
        UserDictionaryReply(entries: entries, invalidLineCount: invalid)
    }

    @Test
    func decodesResponseAndEncodesExactWord() throws {
        let decoded = try JSONDecoder().decode(UserDictionaryReply.self, from: Data(
            #"{"entries":[{"reading":"よみ","surface":"  表記　\t\n\\ "}],"invalid_line_count":2}"#.utf8
        ))
        #expect(decoded.invalidLineCount == 2)
        let entry = try #require(decoded.entries.first)
        #expect(entry.surface.unicodeScalars.elementsEqual("  表記　\t\n\\ ".unicodeScalars))
        let data = try JSONEncoder().encode(entry)
        #expect(try JSONDecoder().decode(UserDictionaryEntry.self, from: data) == entry)
    }

    @Test
    func registrationSelectsRegisteredWordAndFocusesReading() {
        var state = UserDictionaryWindowState()
        #expect(state.begin(.register) == true)
        state.complete(.success(reply([other, word])), operation: .register, word: word)
        #expect(state.entries == [other, word])
        #expect(state.selection == word)
        #expect(state.message == .init(text: "「みっじー」→「mizzy」を登録しました。", isError: false))
        #expect(state.focus == .reading)
        #expect(!state.isSaving)
    }

    @Test
    func deletionClearsSelection() {
        var state = UserDictionaryWindowState()
        state.selection = other
        #expect(state.begin(.delete) == true)
        state.complete(.success(reply([word])), operation: .delete, word: other)
        #expect(state.selection == nil)
        #expect(state.message == .init(text: "「さとう」→「左藤」を削除しました。", isError: false))
        #expect(!state.isSaving)
    }

    @Test(arguments: [
        (-32001, UserDictionaryWindowState.Field.reading), (-32002, .surface),
        (-32004, .reading), (-32602, .reading),
    ])
    func registrationErrorsDisplayRemoteMessageAndReturnToField(code: Int, field: UserDictionaryWindowState.Field) {
        var state = UserDictionaryWindowState()
        #expect(state.begin(.register) == true)
        state.complete(.failure(.remote(code: code, message: "サーバーの文をそのまま表示。")), operation: .register, word: word)
        #expect(state.message == .init(text: "サーバーの文をそのまま表示。", isError: true))
        #expect(state.focus == field)
        #expect(!state.isSaving)
    }

    @Test(arguments: [ServerError.timeout, .disconnected, .invalidResponse, .invalidRequest])
    func uncertainMutationAndFailedListHaveOperationSpecificMessages(error: ServerError) {
        for operation in [UserDictionaryWindowState.Operation.register, .delete, .list] {
            var state = UserDictionaryWindowState()
            state.selection = other
            #expect(state.begin(operation) == true)
            state.complete(.failure(error), operation: operation, word: other)
            let text: String
            switch operation {
            case .list:
                text = "ユーザー辞書を読み込めませんでした。もう一度、窓を開いてください。"
            case .register:
                text = "Calliopeから応答がありませんでした。登録できたかどうかは、窓を開き直して確かめてください。"
                #expect(state.focus == .reading)
            case .delete:
                text = "Calliopeから応答がありませんでした。削除できたかどうかは、窓を開き直して確かめてください。"
            }
            #expect(state.message == .init(text: text, isError: true))
            #expect(!state.isSaving)
        }
    }

    @Test
    func duplicateMessageUsesSubmittedWordAndMakesWhitespaceVisible() {
        for (entry, expected) in [
            (other, "「さとう」→「左藤」は、もう登録されています。"),
            (UserDictionaryEntry(reading: "よみ", surface: " □　\t\r\n\\ "), "「よみ」→「 □□⇥⏎\\ 」は、もう登録されています。"),
        ] {
            var state = UserDictionaryWindowState()
            #expect(state.begin(.register) == true)
            state.complete(.failure(.remote(code: -32003, message: "もう登録されています。")), operation: .register, word: entry)
            #expect(state.message == .init(text: expected, isError: true))
            #expect(state.focus == .reading)
        }
    }

    @Test
    func rereadingKeepsSuccessMessageAndExistingSelection() {
        var state = UserDictionaryWindowState()
        #expect(state.begin(.register) == true)
        state.complete(.success(reply([word])), operation: .register, word: word)
        let message = state.message
        #expect(state.begin(.list) == true)
        state.complete(.success(reply([other, word], invalid: 2)), operation: .list)
        #expect(state.message == message)
        #expect(state.selection == word)
        #expect(state.invalidLineCount == 2)
        #expect(state.begin(.list) == true)
        state.complete(.success(reply([other])), operation: .list)
        #expect(state.selection == nil)
    }

    @Test(arguments: [UserDictionaryWindowState.Operation.register, .delete])
    func successfulListKeepsMutationSuccessAndErrorMessages(operation: UserDictionaryWindowState.Operation) {
        for result in [Result<UserDictionaryReply, ServerError>.success(reply([word])), .failure(.timeout),
                       .failure(.remote(code: -32004, message: "保存できませんでした。（権限がありません）"))] {
            var state = UserDictionaryWindowState()
            state.selection = other
            #expect(state.begin(operation) == true)
            state.complete(result, operation: operation, word: operation == .register ? word : other)
            let message = state.message
            #expect(state.begin(.list) == true)
            state.complete(.success(reply([word])), operation: .list)
            #expect(state.message == message)
        }
    }

    @Test(arguments: [ServerError.timeout, .remote(code: -32004, message: "読み込めませんでした。")])
    func successfulListClearsOnlyThePreviousListFailure(error: ServerError) {
        var state = UserDictionaryWindowState()
        #expect(state.begin(.list) == true)
        state.complete(.failure(error), operation: .list)
        #expect(state.message?.isError == true)
        #expect(state.begin(.list) == true)
        state.complete(.success(reply([word])), operation: .list)
        #expect(state.message == nil)
    }

    @Test
    func reopeningClearsMessageWithoutInterruptingPendingSave() {
        var state = UserDictionaryWindowState()
        #expect(state.begin(.register) == true)
        state.complete(.failure(.timeout), operation: .register, word: word)
        #expect(state.message != nil)
        #expect(state.begin(.register) == true)
        state.clearMessage()
        #expect(state.message == nil)
        #expect(state.isSaving)
        state.complete(.success(reply([word])), operation: .register, word: word)
        #expect(state.message == .init(text: "「みっじー」→「mizzy」を登録しました。", isError: false))
    }

    @Test
    func selectionUsesScalarEqualityForCanonicallyEquivalentSurfaces() {
        let composed = UserDictionaryEntry(reading: "よみ", surface: "が")
        let decomposed = UserDictionaryEntry(reading: "よみ", surface: "か\u{3099}")
        #expect(composed != decomposed)
        #expect(UserDictionaryEntry(reading: "よみ", surface: "か゛") != composed)
        var state = UserDictionaryWindowState()
        state.selection = decomposed
        #expect(state.begin(.list) == true)
        state.complete(.success(reply([composed, decomposed])), operation: .list)
        #expect(state.selection == decomposed)
        #expect(state.begin(.list) == true)
        state.complete(.success(reply([composed])), operation: .list)
        #expect(state.selection == nil)
    }

    @Test(arguments: [UserDictionaryWindowState.Operation.register, .delete])
    func listBeforeMutationDoesNotBlockItOrFinishItsSave(operation: UserDictionaryWindowState.Operation) {
        var state = UserDictionaryWindowState()
        state.selection = other
        #expect(state.begin(.list) == true)
        #expect(!state.isSaving)
        #expect(state.begin(operation) == true)
        #expect(state.isSaving)
        state.complete(.success(reply([other])), operation: .list)
        #expect(state.isSaving)
        #expect(state.begin(.register) == false)
        #expect(state.begin(.delete) == false)
        state.complete(.success(reply([word])), operation: operation, word: operation == .register ? word : other)
        #expect(!state.isSaving)
        #expect(state.entries == [word])
    }

    @Test(arguments: [UserDictionaryWindowState.Operation.register, .delete])
    func listDuringSaveKeepsMutationMessageAndFinalSelection(operation: UserDictionaryWindowState.Operation) {
        var state = UserDictionaryWindowState()
        state.selection = other
        #expect(state.begin(operation) == true)
        #expect(state.begin(.list) == true)
        let entries = operation == .register ? [other, word] : [word]
        state.complete(.success(reply(entries)), operation: operation, word: operation == .register ? word : other)
        let message = UserDictionaryWindowState.Message(
            text: operation == .register ? "「みっじー」→「mizzy」を登録しました。" : "「さとう」→「左藤」を削除しました。",
            isError: false
        )
        #expect(state.message == message)
        #expect(state.selection == (operation == .register ? word : nil))
        #expect(!state.isSaving)
        state.complete(.success(reply(entries)), operation: .list)
        #expect(state.message == message)
        #expect(state.selection == (operation == .register ? word : nil))
        #expect(!state.isSaving)
    }

    @Test
    func failedListDuringSaveDoesNotReleaseTheMutationLock() {
        var state = UserDictionaryWindowState()
        #expect(state.begin(.list) == true)
        #expect(state.begin(.register) == true)
        state.complete(.failure(.timeout), operation: .list)
        #expect(state.isSaving)
        #expect(state.begin(.delete) == false)
        #expect(state.begin(.register) == false)
        state.complete(.success(reply([word])), operation: .register, word: word)
        #expect(!state.isSaving)
        #expect(state.message == .init(text: "「みっじー」→「mizzy」を登録しました。", isError: false))
    }

    @Test
    func onlyPendingMutationsBlockAnotherMutation() {
        var state = UserDictionaryWindowState()
        #expect(state.begin(.delete) == false)
        #expect(state.begin(.register) == true)
        #expect(state.begin(.register) == false)
        #expect(state.begin(.delete) == false)
        #expect(state.begin(.list) == true)
        #expect(state.begin(.list) == true)
        state.complete(.failure(.timeout), operation: .register, word: word)
        #expect(state.begin(.register) == true)
        state.complete(.success(reply([word])), operation: .list)
        #expect(state.isSaving)
    }

    @Test
    func messageDisplaysWhitespaceWithoutChangingStoredSurface() {
        let entry = UserDictionaryEntry(reading: "よみ", surface: " □　\t\r\n\\ ")
        var state = UserDictionaryWindowState()
        #expect(state.begin(.register) == true)
        state.complete(.success(reply([entry])), operation: .register, word: entry)
        #expect(state.message?.text == "「よみ」→「 □□⇥⏎\\ 」を登録しました。")
        #expect(state.entries.first?.surface.unicodeScalars.elementsEqual(entry.surface.unicodeScalars) == true)
    }

    @Test
    func firstListKeepsInitialReadingFocusAndAllowsEditing() {
        var state = UserDictionaryWindowState()
        #expect(state.begin(.list) == true)
        #expect(state.focus == .reading)
        #expect(!state.isSaving)
        state.complete(.success(reply([])), operation: .list)
        #expect(state.focus == .reading)
        let focus = state.takeFocus()
        #expect(focus == .reading)
        #expect(state.focus == nil)
    }

    @Test(arguments: [UserDictionaryWindowState.Operation.register, .delete])
    func onlyRegistrationDisablesEditing(operation: UserDictionaryWindowState.Operation) {
        var state = UserDictionaryWindowState()
        state.selection = other
        _ = state.takeFocus()
        #expect(state.begin(operation) == true)
        #expect(state.isSaving)
        #expect(state.isRegistering == (operation == .register))
        #expect(state.focus == nil)
        #expect(state.begin(.list) == true)
        state.complete(.success(reply([other])), operation: .list)
        #expect(state.isRegistering == (operation == .register))
        state.complete(.success(reply([word])), operation: operation, word: operation == .register ? word : other)
        #expect(!state.isRegistering)
        #expect(!state.isSaving)
        #expect(state.focus == (operation == .register ? .reading : nil))
    }

    @Test(arguments: [ServerError.timeout, .remote(code: -32002, message: "表記のエラー")])
    func deletionFailureDoesNotRequestFocusOrDisableEditing(error: ServerError) {
        var state = UserDictionaryWindowState()
        state.selection = other
        _ = state.takeFocus()
        #expect(state.begin(.delete) == true)
        #expect(!state.isRegistering)
        state.complete(.failure(error), operation: .delete, word: other)
        #expect(state.focus == nil)
        #expect(!state.isRegistering)
    }

    @Test(arguments: [UserDictionaryWindowState.Operation.register, .delete])
    func failedListKeepsMutationFailureAndItsAnnouncement(operation: UserDictionaryWindowState.Operation) {
        for result in [Result<UserDictionaryReply, ServerError>.failure(.timeout),
                       .failure(.remote(code: -32004, message: "保存できませんでした。（権限がありません）"))] {
            var state = UserDictionaryWindowState()
            state.selection = other
            #expect(state.begin(operation) == true)
            state.complete(result, operation: operation, word: operation == .register ? word : other)
            let message = state.message
            for error in [ServerError.timeout, .remote(code: -32004, message: "ユーザー辞書を読み込めませんでした。（権限がありません）")] {
                #expect(state.begin(.list) == true)
                state.complete(.failure(error), operation: .list)
                #expect(state.message == message)
            }
            let announcement = state.takeAnnouncement()
            #expect(announcement == message?.text)
            let repeated = state.takeAnnouncement()
            #expect(repeated == nil)
        }
    }

    @Test
    func emptyListIsShownOnlyAfterAnAuthoritativeReply() {
        var state = UserDictionaryWindowState()
        #expect(!state.hasLoadedEntries)
        #expect(state.begin(.list) == true)
        #expect(!state.hasLoadedEntries)
        state.complete(.failure(.timeout), operation: .list)
        #expect(!state.hasLoadedEntries)
        #expect(state.begin(.list) == true)
        state.complete(.success(reply([])), operation: .list)
        #expect(state.hasLoadedEntries)
        #expect(state.entries.isEmpty)
        state.complete(.failure(.timeout), operation: .list)
        #expect(state.hasLoadedEntries)
        var mutation = UserDictionaryWindowState()
        #expect(mutation.begin(.register) == true)
        mutation.complete(.success(reply([word])), operation: .register, word: word)
        #expect(mutation.hasLoadedEntries)
    }

    @Test(arguments: [UserDictionaryWindowState.Operation.register, .delete])
    func mutationMessagesLimitEachFieldToThirtyCharacters(operation: UserDictionaryWindowState.Operation) {
        for count in [30, 31, 10_000] {
            let entry = UserDictionaryEntry(reading: String(repeating: "あ", count: count), surface: String(repeating: "👩‍💻", count: count))
            var state = UserDictionaryWindowState()
            state.selection = entry
            #expect(state.begin(operation) == true)
            state.complete(.success(reply([entry])), operation: operation, word: entry)
            let reading = String(repeating: "あ", count: 30) + (count > 30 ? "…" : "")
            let surface = String(repeating: "👩‍💻", count: 30) + (count > 30 ? "…" : "")
            let suffix = operation == .register ? "を登録しました。" : "を削除しました。"
            #expect(state.message?.text == "「\(reading)」→「\(surface)」\(suffix)")
            #expect(state.entries == [entry])
            #expect(state.entries.first?.surface.unicodeScalars.elementsEqual(entry.surface.unicodeScalars) == true)
        }
    }

    @Test
    func duplicateMessageAlsoLimitsBothFields() {
        let entry = UserDictionaryEntry(reading: String(repeating: "あ", count: 31), surface: String(repeating: "　", count: 31))
        var state = UserDictionaryWindowState()
        #expect(state.begin(.register) == true)
        state.complete(.failure(.remote(code: -32003, message: "もう登録されています。")), operation: .register, word: entry)
        #expect(state.message?.text == "「\(String(repeating: "あ", count: 30))…」→「\(String(repeating: "□", count: 30))…」は、もう登録されています。")
    }

    @Test
    func duplicateRegistrationIsAnnouncedOnEveryAttempt() {
        var state = UserDictionaryWindowState()
        let expected = "「みっじー」→「mizzy」は、もう登録されています。"
        for _ in 0..<2 {
            #expect(state.begin(.register) == true)
            state.complete(.failure(.remote(code: -32003, message: "もう登録されています。")), operation: .register, word: word)
            let announcement = state.takeAnnouncement()
            #expect(announcement == expected)
            let repeated = state.takeAnnouncement()
            #expect(repeated == nil)
        }
    }

    @Test
    func mutationResultsAreAnnouncedOnceAndListSuccessIsSilent() {
        var state = UserDictionaryWindowState()
        let initial = state.takeAnnouncement()
        #expect(initial == nil)
        for _ in 0..<2 {
            #expect(state.begin(.register) == true)
            state.complete(.failure(.timeout), operation: .register, word: word)
            let announcement = state.takeAnnouncement()
            #expect(announcement == state.message?.text)
            let repeated = state.takeAnnouncement()
            #expect(repeated == nil)
            #expect(state.begin(.list) == true)
            state.complete(.success(reply([word])), operation: .list)
            let reread = state.takeAnnouncement()
            #expect(reread == nil)
        }
        #expect(state.begin(.register) == true)
        state.complete(.success(reply([word])), operation: .register, word: word)
        state.clearMessage()
        let cleared = state.takeAnnouncement()
        #expect(cleared == nil)
    }


    @Test(arguments: [UserDictionaryWindowState.Operation.register, .delete])
    func failedListReplacesMutationSuccessAndAnnouncesTheFailure(operation: UserDictionaryWindowState.Operation) {
        for error in [ServerError.timeout, .remote(code: -32004, message: "ユーザー辞書を読み込めませんでした。（権限がありません）")] {
            var state = UserDictionaryWindowState()
            state.selection = other
            #expect(state.begin(operation) == true)
            state.complete(.success(reply([word])), operation: operation, word: operation == .register ? word : other)
            #expect(state.message?.isError == false)
            _ = state.takeAnnouncement()
            #expect(state.begin(.list) == true)
            state.complete(.failure(error), operation: .list)
            let expected = error == .timeout
                ? "ユーザー辞書を読み込めませんでした。もう一度、窓を開いてください。"
                : "ユーザー辞書を読み込めませんでした。（権限がありません）"
            #expect(state.message == .init(text: expected, isError: true))
            let announcement = state.takeAnnouncement()
            #expect(announcement == expected)
            #expect(state.begin(.list) == true)
            state.complete(.success(reply([word])), operation: .list)
            #expect(state.message == nil)
        }
    }

}
