import Carbon
import Foundation

func currentInputSourceID() -> String? {
    guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
        let property = TISGetInputSourceProperty(source, kTISPropertyInputSourceID)
    else {
        return nil
    }
    return Unmanaged<CFString>.fromOpaque(property).takeUnretainedValue() as String
}

guard CommandLine.arguments.count == 2 else {
    print("使い方：swift scripts/start-ime.swift <アプリのパス>")
    exit(EXIT_FAILURE)
}

let beforeID = currentInputSourceID()
let formatter = DateFormatter()
formatter.locale = Locale(identifier: "en_US_POSIX")
formatter.dateFormat = "yyyy-MM-dd HH:mm:ssZ"

let launch = Process()
launch.executableURL = URL(fileURLWithPath: "/usr/bin/open")
launch.arguments = ["-g", CommandLine.arguments[1]]
launch.standardOutput = FileHandle.nullDevice

let startTime = formatter.string(from: Date())
var ready = false

do {
    // macOSからの起動と辞書同期の挙動をそろえるため、環境変数を限定する。
    var environment = ProcessInfo.processInfo.environment.filter {
        ["HOME", "USER", "LOGNAME", "TMPDIR"].contains($0.key)
    }
    environment["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
    let launchctl = Process()
    launchctl.executableURL = URL(fileURLWithPath: "/bin/launchctl")
    launchctl.arguments = ["getenv", "SSH_AUTH_SOCK"]
    let socketOutput = Pipe()
    launchctl.standardOutput = socketOutput
    try launchctl.run()
    let socket = String(decoding: socketOutput.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        .trimmingCharacters(in: .whitespacesAndNewlines)
    launchctl.waitUntilExit()
    if !socket.isEmpty {
        environment["SSH_AUTH_SOCK"] = socket
    }
    launch.environment = environment

    let stop = Process()
    stop.executableURL = URL(fileURLWithPath: "/usr/bin/pkill")
    stop.arguments = ["-x", "CalliopeIME"]
    try stop.run()
    stop.waitUntilExit()
    if stop.terminationStatus == 0 || stop.terminationStatus == 1 {
        try launch.run()
        launch.waitUntilExit()
        if launch.terminationStatus == 0 {
            for _ in 0..<20 {
                // TISの選択変更通知を受け取るため、待機中もRunLoopを回す。
                RunLoop.current.run(until: Date(timeIntervalSinceNow: 1))
                let log = Process()
                log.executableURL = URL(fileURLWithPath: "/usr/bin/log")
                log.arguments = [
                    "show", "--start", startTime, "--style", "compact",
                    "--predicate", "process == \"CalliopeIME\" AND eventMessage == \"event=ready\"",
                ]
                let output = Pipe()
                log.standardOutput = output
                log.standardError = FileHandle.nullDevice
                try log.run()
                let data = output.fileHandleForReading.readDataToEndOfFile()
                log.waitUntilExit()
                guard log.terminationStatus == 0 else { break }
                // 検索条件などの見出しを、起動完了のログと取り違えない。
                if String(decoding: data, as: UTF8.self).split(separator: "\n").contains(where: {
                    $0.hasSuffix(" event=ready")
                }) {
                    ready = true
                    break
                }
            }
        }
    }
} catch {
    ready = false
}

let afterID = currentInputSourceID()
let unchanged = beforeID != nil && beforeID == afterID
print(ready ? "CalliopeIMEの起動を確認しました。" : "起動を確認できませんでした。")
if let beforeID, let afterID {
    print(unchanged
        ? "選択中の入力ソースは変わりませんでした（\(afterID)）。"
        : "選択中の入力ソースが変わりました（\(beforeID)→\(afterID)）。")
} else {
    print("入力ソースのIDを読み取れませんでした（起動前：\(beforeID ?? "取得失敗")、起動後：\(afterID ?? "取得失敗")）。")
}
exit(ready ? EXIT_SUCCESS : EXIT_FAILURE)
