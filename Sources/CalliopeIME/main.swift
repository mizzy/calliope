import Cocoa
import InputMethodKit
import CalliopeCore
import os

signal(SIGPIPE, SIG_IGN)

let serverLogger = Logger(subsystem: Bundle.main.bundleIdentifier ?? "com.github.mizzy.inputmethod.Calliope", category: "server")
let logServerEvent: (ServerEvent) -> Void = { serverLogger.notice("\($0.line, privacy: .public)") }

guard let connectionName = Bundle.main.object(forInfoDictionaryKey: "InputMethodConnectionName") as? String,
      let bundleIdentifier = Bundle.main.bundleIdentifier,
      let executableURL = Bundle.main.executableURL,
      let resourceURL = Bundle.main.resourceURL else {
    serverLogger.notice("event=bundle_metadata_missing")
    exit(1)
}

let inputLogger = Logger(subsystem: bundleIdentifier, category: "input")

// IMKServerをプロセスの終了まで保持する。
guard let server = IMKServer(name: connectionName, bundleIdentifier: bundleIdentifier) else {
    serverLogger.notice("event=input_method_server_failed")
    exit(1)
}

// 候補パネルもアプリで1つだけ保持し、選択位置は各controllerのsessionに従わせる。
let candidateWindow = CandidatePanel()
let emojiDrawability = EmojiDrawability()

let configuredUserDictionaryPath = userDictionaryPath(
    defaultsValue: UserDefaults.standard.string(forKey: "UserDictionaryPath"),
    homeDirectory: NSHomeDirectory()
)

let conversionServer = ServerProcess(
    executableURL: executableURL.deletingLastPathComponent().appendingPathComponent("calliope-server"),
    arguments: [
        resourceURL.appendingPathComponent("dict/calliope.dict").path,
        configuredUserDictionaryPath,
        "--zenz-model", zenzModelPath(homeDirectory: NSHomeDirectory()),
        "--learning", learningPath(homeDirectory: NSHomeDirectory()),
    ] + userDictionarySyncArguments(
        remote: UserDefaults.standard.string(forKey: "UserDictionarySyncRemote"),
        approvedRemote: UserDefaults.standard.string(forKey: "UserDictionarySyncApprovedRemote"),
        homeDirectory: NSHomeDirectory()
    ),
    log: logServerEvent
)
let learningClear = LearningClear(send: { completion in
    conversionServer.send(method: "clear_learning", params: EmptyParams(), timeout: 2, completion: completion)
}, log: logServerEvent)

conversionServer.start {
    conversionServer.send(method: "ping", params: EmptyParams(), timeout: 5) { (result: Result<EmptyResult, ServerError>) in
        switch result {
        case .success:
            logServerEvent(.ready)
            learningClear.serverReady()
        case .failure(let error):
            logServerEvent(.pingFailed(.init(error)))
        }
    }
}

NSApplication.shared.run()
