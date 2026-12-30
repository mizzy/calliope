import Foundation

public protocol CompositionClient {
    var hasMarkedText: Bool { get }
    func insertText(_ text: String)
    func setMarkedText(_ text: String, focusedSegmentRange: NSRange?)
}

public final class ClientComposition {
    private var session = InputSession()
    private var trustsMarkedRange = false
    private let onCompositionLost: (String, String) -> Void

    public init(onCompositionLost: @escaping (String, String) -> Void = { _, _ in }) {
        self.onCompositionLost = onCompositionLost
    }

    public var stateKind: String { session.stateKind }
    public var markedText: String { session.markedText }
    public var candidateSelection: CandidateSelection? { session.candidateSelection }
    public var candidateGeneration: UUID { session.candidateGeneration }
    public var focusedSegmentRange: NSRange? { session.focusedSegmentRange }

    public func handle(_ key: Key, client: CompositionClient) -> KeyResult {
        _ = reconcile(client: client, entry: "key")
        let result = session.handle(key)
        apply(result.update, client: client)
        return result
    }

    public func receiveConversion(
        id: Int, result: Result<ConversionResult, ServerError>, client: CompositionClient
    ) -> InputUpdate? {
        guard !reconcile(client: client, entry: "conversion") else { return nil }
        guard let update = session.receiveConversion(id: id, result: result) else { return nil }
        apply(update, client: client)
        return update
    }

    public func selectCandidate(at index: Int, generation: UUID, client: CompositionClient) -> InputUpdate? {
        guard !reconcile(client: client, entry: "candidate") else { return nil }
        guard let update = session.selectCandidate(at: index, generation: generation) else { return nil }
        apply(update, client: client)
        return update
    }

    public func commitComposition(client: CompositionClient?) {
        // フォーカス移動時は範囲を答えられないことがある。
        // 打った文字を失わないよう、照合せず確定する。
        let update = session.commitComposition()
        trustsMarkedRange = false
        if let client { apply(update, client: client) }
    }

    private func reconcile(client: CompositionClient, entry: String) -> Bool {
        guard !session.markedText.isEmpty, trustsMarkedRange, !client.hasMarkedText else { return false }
        let state = session.stateKind
        session.discardComposition()
        trustsMarkedRange = false
        onCompositionLost(state, entry)
        return true
    }

    private func apply(_ update: InputUpdate, client: CompositionClient) {
        if let commit = update.commit { client.insertText(commit) }
        if update.refreshMarkedText {
            client.setMarkedText(session.markedText, focusedSegmentRange: session.focusedSegmentRange)
            trustsMarkedRange = !session.markedText.isEmpty && client.hasMarkedText
        }
    }
}
