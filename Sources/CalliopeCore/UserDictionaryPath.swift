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
