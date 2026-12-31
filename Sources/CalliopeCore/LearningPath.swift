import Foundation

public func learningPath(homeDirectory: String) -> String {
    (homeDirectory as NSString).appendingPathComponent("Library/Application Support/Calliope/learning.tsv")
}
