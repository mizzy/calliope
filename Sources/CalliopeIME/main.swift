import Cocoa
import InputMethodKit
import CalliopeCore
import os

signal(SIGPIPE, SIG_IGN)

guard let connectionName = Bundle.main.object(forInfoDictionaryKey: "InputMethodConnectionName") as? String,
      let bundleIdentifier = Bundle.main.bundleIdentifier,
      let executableURL = Bundle.main.executableURL,
      let resourceURL = Bundle.main.resourceURL else {
    NSLog("Calliope: missing input method bundle metadata.")
    exit(1)
}

let inputLogger = Logger(subsystem: bundleIdentifier, category: "input")

// IMKServerをプロセスの終了まで保持する。
guard let server = IMKServer(name: connectionName, bundleIdentifier: bundleIdentifier) else {
    NSLog("Calliope: failed to create the input method server.")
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
    ] + userDictionarySyncArguments(
        remote: UserDefaults.standard.string(forKey: "UserDictionarySyncRemote"),
        approvedRemote: UserDefaults.standard.string(forKey: "UserDictionarySyncApprovedRemote"),
        homeDirectory: NSHomeDirectory()
    ),
    log: { NSLog("%@", $0) }
)
conversionServer.start {
    conversionServer.send(method: "ping", params: EmptyParams(), timeout: 5) { (result: Result<EmptyResult, ServerError>) in
        switch result {
        case .success:
            NSLog("calliope-server: ready")
        case .failure(let error):
            NSLog("calliope-server: ping failed: %@", String(describing: error))
        }
    }
}

NSApplication.shared.run()
