import Carbon
import Darwin
import Foundation

func currentInputSourceID() -> String? {
    guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
        let property = TISGetInputSourceProperty(source, kTISPropertyInputSourceID)
    else {
        return nil
    }
    return Unmanaged<CFString>.fromOpaque(property).takeUnretainedValue() as String
}

func stopIME(installedAppPath: String) throws -> Bool {
    func requestStop() throws -> Bool {
        let stop = Process()
        stop.executableURL = URL(fileURLWithPath: "/usr/bin/pkill")
        stop.arguments = ["-x", "CalliopeIME"]
        try stop.run()
        stop.waitUntilExit()
        return stop.terminationStatus == 0 || stop.terminationStatus == 1
    }
    guard try requestStop() else { return false }

    let executableDirectory = URL(fileURLWithPath: installedAppPath)
        .appendingPathComponent("Contents/MacOS").path + "/"
    let deadline = ProcessInfo.processInfo.systemUptime + 5
    while ProcessInfo.processInfo.systemUptime < deadline {
        let check = Process()
        check.executableURL = URL(fileURLWithPath: "/bin/ps")
        check.arguments = ["-ax", "-o", "comm="]
        let output = Pipe()
        check.standardOutput = output
        try check.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        check.waitUntilExit()
        guard check.terminationStatus == 0 else { return false }
        // 実行ファイルのパスを前方一致で調べ、別の場所の同名プロセスは待たない。
        let running = String(decoding: data, as: UTF8.self).split(separator: "\n").contains {
            $0.trimmingCharacters(in: .whitespaces).hasPrefix(executableDirectory)
        }
        if !running { return true }
        guard try requestStop() else { return false }
        let remaining = deadline - ProcessInfo.processInfo.systemUptime
        guard remaining > 0 else { return false }
        Thread.sleep(forTimeInterval: min(0.1, remaining))
    }
    return false
}

func launchIME(installedAppPath: String) throws -> Bool {
    let launch = Process()
    launch.executableURL = URL(fileURLWithPath: "/usr/bin/open")
    launch.arguments = ["-g", installedAppPath]
    launch.standardOutput = FileHandle.nullDevice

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

    try launch.run()
    launch.waitUntilExit()
    return launch.terminationStatus == 0
}

func failAndRelaunch(_ message: String, installedAppPath: String) -> Never {
    print(message)
    do {
        if try launchIME(installedAppPath: installedAppPath) == false {
            print("入れる先のアプリを起動できませんでした。")
        }
    } catch {
        print("入れる先のアプリを起動できませんでした：\(error.localizedDescription)")
    }
    exit(EXIT_FAILURE)
}

guard CommandLine.arguments.count == 4 else {
    print("使い方：swift scripts/install-ime.swift <ビルドしたアプリのパス> <入れる先のアプリのパス> <lsregisterのパス>")
    exit(EXIT_FAILURE)
}

let builtAppPath = CommandLine.arguments[1]
let installedAppPath = CommandLine.arguments[2]
let beforeID = currentInputSourceID()
if let beforeID {
    print("入れ替えの前の入力ソース：\(beforeID)")
} else {
    print("入れ替えの前の入力ソースのIDを読み取れませんでした。")
}

guard (try? stopIME(installedAppPath: installedAppPath)) == true else {
    print("IMEを止められませんでした。")
    exit(EXIT_FAILURE)
}

let replacing = FileManager.default.fileExists(atPath: installedAppPath)
// 入れ替え中も、入れる先のパスが存在し続けるようにする。
let result = replacing
    ? renamex_np(builtAppPath, installedAppPath, UInt32(RENAME_SWAP))
    : rename(builtAppPath, installedAppPath)
guard result == 0 else {
    let error = errno
    failAndRelaunch(
        "アプリを差し替えられませんでした：\(String(cString: strerror(error)))（errno=\(error)）。",
        installedAppPath: installedAppPath)
}

do {
    let register = Process()
    register.executableURL = URL(fileURLWithPath: CommandLine.arguments[3])
    register.arguments = ["-f", installedAppPath]
    try register.run()
    register.waitUntilExit()
    guard register.terminationStatus == 0 else {
        failAndRelaunch(
            "アプリを登録できませんでした（終了コード：\(register.terminationStatus)）。",
            installedAppPath: installedAppPath)
    }
} catch {
    failAndRelaunch(
        "アプリを登録できませんでした：\(error.localizedDescription)",
        installedAppPath: installedAppPath)
}

if replacing {
    do {
        try FileManager.default.removeItem(atPath: builtAppPath)
    } catch {
        print("警告：古いアプリを削除できませんでした：\(error.localizedDescription)")
    }
}

guard (try? stopIME(installedAppPath: installedAppPath)) == true else {
    failAndRelaunch("登録後にIMEを止められませんでした。", installedAppPath: installedAppPath)
}

let formatter = DateFormatter()
formatter.locale = Locale(identifier: "en_US_POSIX")
formatter.dateFormat = "yyyy-MM-dd HH:mm:ssZ"

let startTime = formatter.string(from: Date())
var ready = false

do {
    if try launchIME(installedAppPath: installedAppPath) {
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
