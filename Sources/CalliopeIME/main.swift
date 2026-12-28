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

let candidateLogger = Logger(subsystem: bundleIdentifier, category: "candidates")

// IMKServerをプロセスの終了まで保持する。
guard let server = IMKServer(name: connectionName, bundleIdentifier: bundleIdentifier) else {
    NSLog("Calliope: failed to create the input method server.")
    exit(1)
}

// 候補パネルもアプリで1つだけ保持し、選択位置は各controllerのsessionに従わせる。
let candidateWindow: IMKCandidates = {
    guard let window = IMKCandidates(server: server, panelType: kIMKSingleColumnScrollingCandidatePanel) else {
        NSLog("Calliope: failed to create the candidate window.")
        exit(1)
    }
    window.setAttributes([IMKCandidatesSendServerKeyEventFirst: true])
    return window
}()

let conversionServer = ServerProcess(
    executableURL: executableURL.deletingLastPathComponent().appendingPathComponent("calliope-server"),
    arguments: [resourceURL.appendingPathComponent("dict/calliope.dict").path],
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
