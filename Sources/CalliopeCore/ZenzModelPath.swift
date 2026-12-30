import Foundation

public func zenzModelPath(homeDirectory: String) -> String {
    (homeDirectory as NSString).appendingPathComponent("Library/Application Support/Calliope/zenz.gguf")
}
