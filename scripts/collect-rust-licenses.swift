import Foundation

struct LicenseError: Error, CustomStringConvertible {
    let description: String
}

struct Metadata: Decodable {
    struct Package: Decodable {
        let id: String
        let name: String
        let version: String
        let source: String?
        let manifestPath: String
    }

    struct Resolve: Decodable {
        struct Node: Decodable {
            struct Dependency: Decodable {
                struct Kind: Decodable {
                    let kind: String?
                }
                let pkg: String
                let depKinds: [Kind]
            }
            let id: String
            let deps: [Dependency]
        }
        let nodes: [Node]
    }

    let packages: [Package]
    let resolve: Resolve
}

func run(_ arguments: [String]) throws -> Data {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
    process.arguments = arguments
    let output = Pipe()
    process.standardOutput = output
    do {
        try process.run()
    } catch {
        throw LicenseError(description: "\(arguments[0])を起動できません。")
    }
    let data = output.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    guard process.terminationReason == .exit, process.terminationStatus == 0 else {
        throw LicenseError(description: "\(arguments[0])の実行に失敗しました。")
    }
    return data
}

let fileManager = FileManager.default

func files(in directory: URL) throws -> [String] {
    // パス形式の列挙はエラーを通知しないので、各ディレクトリを別に読み取る。
    _ = try fileManager.contentsOfDirectory(atPath: directory.path)
    guard let entries = fileManager.enumerator(atPath: directory.path) else {
        throw LicenseError(description: "ファイル一覧を読み取れません。")
    }
    var files: [String] = []
    for case let relativePath as String in entries {
        let file = directory.appendingPathComponent(relativePath)
        let values = try file.resourceValues(forKeys: [.isRegularFileKey, .isDirectoryKey])
        if values.isDirectory == true {
            _ = try fileManager.contentsOfDirectory(atPath: file.path)
        } else if values.isRegularFile == true {
            files.append(relativePath)
        }
    }
    return files
}

do {
    guard CommandLine.arguments.count == 2 else {
        throw LicenseError(description: "使い方：swift scripts/collect-rust-licenses.swift <出力先のディレクトリ>")
    }
    let output = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
    let data = try run([
        "cargo", "metadata", "--format-version", "1", "--locked",
        "--filter-platform", "aarch64-apple-darwin",
    ])
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    let metadata: Metadata
    do {
        metadata = try decoder.decode(Metadata.self, from: data)
    } catch {
        throw LicenseError(description: "Cargoの依存情報を読み取れません。")
    }
    guard let server = metadata.packages.first(where: { $0.name == "calliope-server" && $0.source == nil }) else {
        throw LicenseError(description: "calliope-serverの依存情報がありません。")
    }
    let nodes = Dictionary(uniqueKeysWithValues: metadata.resolve.nodes.map { ($0.id, $0) })
    var pending = [server.id]
    var visited = Set<String>()
    while let id = pending.popLast() {
        guard visited.insert(id).inserted else { continue }
        guard let node = nodes[id] else {
            throw LicenseError(description: "依存グラフのノードがありません。")
        }
        for dependency in node.deps where dependency.depKinds.contains(where: { $0.kind == nil }) {
            pending.append(dependency.pkg)
        }
    }

    let packages = metadata.packages.filter { visited.contains($0.id) && $0.source != nil }
    let packageNames = Set(packages.map { "\($0.name)-\($0.version)" })
    // 依存の更新時に、手で補ったライセンスの見直し漏れを防ぐ。
    if fileManager.fileExists(atPath: output.path) {
        let stale = try fileManager.contentsOfDirectory(
            at: output, includingPropertiesForKeys: [.isDirectoryKey]
        ).filter {
            try $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true
                && !packageNames.contains($0.lastPathComponent)
        }.map(\.lastPathComponent)
        guard stale.isEmpty else {
            throw LicenseError(description: "使われていないライセンスのディレクトリがあります：\(stale.sorted().joined(separator: ", "))")
        }
    }

    let prefixes = ["LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"]
    let sourceExtensions: Set<String> = [
        "rs", "c", "h", "cc", "hh", "cpp", "hpp", "cxx", "hxx", "m", "mm", "s", "asm",
        "swift", "py", "rb", "sh", "js", "jsx", "ts", "tsx", "go", "java", "kt", "cs",
    ]
    var missing: [String] = []
    for package in packages.sorted(by: { $0.id < $1.id }) {
        let name = "\(package.name)-\(package.version)"
        let root = URL(fileURLWithPath: package.manifestPath).deletingLastPathComponent().resolvingSymlinksInPath()
        let destination = output.appendingPathComponent(name, isDirectory: true)
        try fileManager.createDirectory(at: destination, withIntermediateDirectories: true)
        let licenses = try files(in: root).filter { relativePath in
            let file = root.appendingPathComponent(relativePath)
            return prefixes.contains(where: { file.lastPathComponent.uppercased().hasPrefix($0) })
                && !sourceExtensions.contains(file.pathExtension.lowercased())
        }
        for relativePath in licenses {
            let file = root.appendingPathComponent(relativePath)
            let target = destination.appendingPathComponent(relativePath)
            try fileManager.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            if fileManager.fileExists(atPath: target.path) {
                try fileManager.removeItem(at: target)
            }
            try fileManager.copyItem(at: file, to: target)
        }
        if licenses.isEmpty, try files(in: destination).isEmpty {
            missing.append(name)
        }
    }
    guard missing.isEmpty else {
        throw LicenseError(description: "ライセンス文がありません：\(missing.sorted().joined(separator: ", "))")
    }

    let sysroot = String(decoding: try run(["rustc", "--print", "sysroot"]), as: UTF8.self)
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let copyright = URL(fileURLWithPath: sysroot).appendingPathComponent("share/doc/rust/COPYRIGHT-library.html")
    if fileManager.fileExists(atPath: copyright.path) {
        let destination = output.appendingPathComponent("rust-standard-library", isDirectory: true)
        try fileManager.createDirectory(at: destination, withIntermediateDirectories: true)
        let target = destination.appendingPathComponent(copyright.lastPathComponent)
        if fileManager.fileExists(atPath: target.path) {
            try fileManager.removeItem(at: target)
        }
        try fileManager.copyItem(at: copyright, to: target)
    } else {
        FileHandle.standardError.write(Data("警告：Rust標準ライブラリの著作権表示が見つかりません。\n".utf8))
    }
} catch {
    let message = (error as? LicenseError)?.description ?? "ライセンスの読み書きに失敗しました：\(error.localizedDescription)"
    FileHandle.standardError.write(Data("\(message)\n".utf8))
    exit(EXIT_FAILURE)
}
