import Foundation

public final class UserDictionaryFieldUndoHistory {
    private var managers: [UndoManager] = []

    public init() {}

    public func remember(_ manager: UndoManager?) {
        guard let manager, !managers.contains(where: { $0 === manager }) else { return }
        managers.append(manager)
    }

    public func clear() {
        for manager in managers { manager.removeAllActions() }
        managers.removeAll()
    }
}
