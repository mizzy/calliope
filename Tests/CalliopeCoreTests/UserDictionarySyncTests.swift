import Foundation
import Testing
@testable import CalliopeCore

struct UserDictionarySyncTests {
    @Test
    func argumentsIgnoreEmptySettingsAndPreserveAddresses() {
        let state = ["--sync-state", "/Users/test/Library/Application Support/Calliope/sync"]
        for remote in [nil, ""] as [String?] {
            #expect(userDictionarySyncArguments(remote: remote, approvedRemote: "/tmp/remote.git", homeDirectory: "/Users/test") == state)
        }
        let expected = state + ["--sync-remote", "/tmp/remote.git"]
        for approved in [nil, ""] as [String?] {
            #expect(userDictionarySyncArguments(remote: "/tmp/remote.git", approvedRemote: approved, homeDirectory: "/Users/test") == expected)
        }
        #expect(userDictionarySyncArguments(remote: " address ", approvedRemote: " address ", homeDirectory: "/Users/test")
            == state + ["--sync-remote", " address ", "--sync-approved", " address "])
    }

    @Test
    func decodesAbsentNullAndEverySyncState() throws {
        for value in ["", ",\"sync\":null"] {
            let reply = try JSONDecoder().decode(UserDictionaryReply.self, from: Data("{\"entries\":[],\"invalid_line_count\":0\(value)}".utf8))
            #expect(reply.sync == nil)
        }
        for running in [false, true] {
            for last in ["null", "{\"at\":1700000000,\"error\":null}", "{\"at\":1700000000,\"error\":\"失敗の文。\"}"] {
                let reply = try JSONDecoder().decode(UserDictionaryReply.self, from: Data("{\"entries\":[],\"invalid_line_count\":0,\"sync\":{\"running\":\(running),\"last\":\(last)}}".utf8))
                #expect(reply.sync?.running == running)
                #expect((reply.sync?.last == nil) == (last == "null"))
                if last != "null" { #expect(reply.sync?.last?.at == 1_700_000_000) }
            }
        }
    }

    @Test
    func fixedTextUsesLocalTimeAndKeepsLastResultWhileRunning() throws {
        let zone = try #require(TimeZone(identifier: "Asia/Tokyo"))
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let at = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 30, hour: 12, minute: 34)))
        #expect(userDictionarySyncMessage(nil, now: at, timeZone: zone) == nil)
        #expect(userDictionarySyncMessage(.init(running: false, last: nil), now: at, timeZone: zone)?.text == "同期: まだしていません。")
        #expect(userDictionarySyncMessage(.init(running: true, last: nil), now: at, timeZone: zone)?.text == "同期しています…")
        for running in [false, true] {
            let success = UserDictionarySyncState(running: running, last: .init(at: at.timeIntervalSince1970, error: nil))
            #expect(userDictionarySyncMessage(success, now: at, timeZone: zone) == .init(text: "同期: 12:34に済みました。", isError: false))
            #expect(userDictionarySyncMessage(success, now: at.addingTimeInterval(86400), timeZone: zone)?.text == "同期: 12/30 12:34に済みました。")
            let failure = UserDictionarySyncState(running: running, last: .init(at: at.timeIntervalSince1970, error: "同期先につながりません。"))
            #expect(userDictionarySyncMessage(failure, now: at, timeZone: zone) == .init(text: "同期: 12:34に失敗しました。同期先につながりません。", isError: true))
            #expect(userDictionarySyncMessage(failure, now: at.addingTimeInterval(86400), timeZone: zone)?.text == "同期: 12/30 12:34に失敗しました。同期先につながりません。")
        }
        let utc = try #require(TimeZone(identifier: "UTC"))
        let success = UserDictionarySyncState(running: false, last: .init(at: at.timeIntervalSince1970, error: nil))
        #expect(userDictionarySyncMessage(success, now: at, timeZone: utc)?.text == "同期: 03:34に済みました。")
    }

    @Test
    func listSuccessKeepsSelectionMessageFocusAndDoesNotAnnounce() {
        let word = UserDictionaryEntry(reading: "あ", surface: "亜")
        var state = UserDictionaryWindowState()
        #expect(state.begin(.register) == true)
        state.complete(.success(.init(entries: [word], invalidLineCount: 0)), operation: .register, word: word)
        let message = state.message
        _ = state.takeFocus()
        _ = state.takeAnnouncement()
        let sync = UserDictionarySyncState(running: true, last: .init(at: 123, error: nil))
        state.complete(.success(.init(entries: [word], invalidLineCount: 2, sync: sync)), operation: .list)
        #expect(state.selection == word)
        #expect(state.message == message)
        #expect(state.focus == nil)
        #expect(state.sync == sync)
        #expect(state.invalidLineCount == 2)
        #expect(state.takeAnnouncement() == nil)
        state.complete(.failure(.timeout), operation: .list)
        #expect(state.message?.isError == true)
        #expect(state.selection == word)
        #expect(state.sync == sync)
        #expect(state.takeAnnouncement() == state.message?.text)
        state.complete(.failure(.timeout), operation: .list)
        #expect(state.takeAnnouncement() == nil)
    }

    @Test(arguments: [ServerError.timeout, .remote(code: -32004, message: "読み込めませんでした。")])
    func listSuccessClearsListFailure(error: ServerError) {
        var state = UserDictionaryWindowState()
        let word = UserDictionaryEntry(reading: "あ", surface: "亜")
        state.selection = word
        _ = state.takeFocus()
        state.complete(.failure(error), operation: .list)
        #expect(state.message?.isError == true)
        state.complete(.failure(error), operation: .list)
        #expect(state.message?.isError == true)
        state.complete(.success(.init(entries: [word], invalidLineCount: 0)), operation: .list)
        #expect(state.message == nil)
        #expect(state.takeAnnouncement() == nil)
        #expect(state.selection == word)
        #expect(state.focus == nil)
    }

    @Test(arguments: [UserDictionaryWindowState.Operation.register, .delete])
    func listSuccessKeepsMutationMessagesAndPendingAnnouncement(operation: UserDictionaryWindowState.Operation) {
        let word = UserDictionaryEntry(reading: "あ", surface: "亜")
        let reply = UserDictionaryReply(entries: [word], invalidLineCount: 0)
        for result in [Result<UserDictionaryReply, ServerError>.success(reply), .failure(.timeout)] {
            var state = UserDictionaryWindowState()
            state.selection = word
            state.complete(result, operation: operation, word: word)
            let message = state.message
            let focus = state.focus
            let selection = state.selection
            state.complete(.success(reply), operation: .list)
            #expect(state.message == message)
            #expect(state.focus == focus)
            #expect(state.selection == selection)
            #expect(state.takeAnnouncement() == message?.text)
        }
    }
}
