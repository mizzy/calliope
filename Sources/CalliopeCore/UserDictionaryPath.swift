import Foundation

public func userDictionaryPath(defaultsValue: String?, homeDirectory: String) -> String {
    let path = defaultsValue.flatMap { $0.isEmpty ? nil : $0 }
        ?? "~/Library/Application Support/Calliope/user-dictionary.tsv"
    if path == "~" { return homeDirectory }
    if path.hasPrefix("~/") {
        return (homeDirectory as NSString).appendingPathComponent(String(path.dropFirst(2)))
    }
    return path
}

public func userDictionaryDisplayPath(_ path: String, homeDirectory: String) -> String {
    if path == homeDirectory { return "~" }
    let prefix = homeDirectory.hasSuffix("/") ? homeDirectory : homeDirectory + "/"
    if path.hasPrefix(prefix) { return "~/" + path.dropFirst(prefix.count) }
    return path
}
