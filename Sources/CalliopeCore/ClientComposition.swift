import Foundation

public enum MarkedTextState: Equatable, Sendable {
    case present(NSRange)
    case absent
    case unknown

    public init(range: NSRange, selectedLocation: @autoclosure () -> Int) {
        if range.length == NSNotFound {
            self = .unknown
        } else if range.location == NSNotFound {
            self = .absent
        } else if range.length == 0 {
            self = range.location == selectedLocation() ? .absent : .unknown
        } else {
            self = .present(range)
        }
    }
}

public protocol CompositionClient {
    var markedTextState: MarkedTextState { get }
    func insertText(_ text: String)
    func setMarkedText(_ text: String, focusedSegmentRange: NSRange?)
}

public final class ClientComposition {
    private var session: InputSession
    private var trustsMarkedRange = false
    private var previousMarkedLocation: Int?
    private var reportedMovement = false
    private let onMarkedRangeMoved: (Int) -> Void
    private let onCompositionLost: (String, String) -> Void
    private let onLearn: (LearnParams) -> Void
    private let onForget: (ForgetParams) -> Void

    public init(
        correctsTypos: @escaping () -> Bool,
        learnsConversions: @escaping () -> Bool,
        isSecureInput: @escaping () -> Bool,
        onLearn: @escaping (LearnParams) -> Void,
        onForget: @escaping (ForgetParams) -> Void,
        onMarkedRangeMoved: @escaping (Int) -> Void = { _ in },
        onCompositionLost: @escaping (String, String) -> Void = { _, _ in }
    ) {
        session = InputSession(correctsTypos: correctsTypos, learnsConversions: learnsConversions, isSecureInput: isSecureInput)
        self.onLearn = onLearn
        self.onForget = onForget
        self.onMarkedRangeMoved = onMarkedRangeMoved
        self.onCompositionLost = onCompositionLost
    }

    public var stateKind: String { session.stateKind }
    public var markedText: String { session.markedText }
    public var candidateSelection: CandidateSelection? { session.candidateSelection }
    public var candidateGeneration: UUID { session.candidateGeneration }
    public var focusedSegmentRange: NSRange? { session.focusedSegmentRange }

    public func handle(_ key: Key, client: CompositionClient) -> KeyResult {
        var before = session
        if reconcile(client: client, entry: "key") {
            switch key {
            case .space where before.keepsAlphabet:
                return KeyResult(
                    handled: false, effect: nil,
                    update: InputUpdate(commit: nil, refreshMarkedText: false)
                )
            case .character, .space(shift: true): break
            default:
                return KeyResult(
                    handled: before.handle(key).handled, effect: nil,
                    update: InputUpdate(commit: nil, refreshMarkedText: false)
                )
            }
        }
        let result = session.handle(key)
        apply(result.update, client: client)
        return result
    }

    public func receiveConversion(
        id: Int, result: Result<ConversionResult, ServerError>, client: CompositionClient
    ) -> InputUpdate? {
        var probe = session
        guard probe.receiveConversion(id: id, result: result) != nil else { return nil }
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
        resetTracking()
        if let client { apply(update, client: client) }
    }

    private func reconcile(client: CompositionClient, entry: String) -> Bool {
        guard !session.markedText.isEmpty, trustsMarkedRange else { return false }
        let generation = session.candidateGeneration
        let marked = client.markedTextState
        guard generation == session.candidateGeneration else { return false }
        switch marked {
        case .absent:
            let state = session.stateKind
            session.discardComposition()
            resetTracking()
            onCompositionLost(state, entry)
            return true
        case .present(let range) where entry == "key":
            let previous = previousMarkedLocation
            previousMarkedLocation = range.location
            if let previous, previous != range.location, !reportedMovement {
                reportedMovement = true
                onMarkedRangeMoved(range.location - previous)
            }
        default: break
        }
        return false
    }

    private func resetTracking() {
        trustsMarkedRange = false
        previousMarkedLocation = nil
        reportedMovement = false
    }

    private func apply(_ update: InputUpdate, client: CompositionClient) {
        if let forget = update.forget { onForget(forget) }
        if update.commit != nil || session.markedText.isEmpty { resetTracking() }
        if let commit = update.commit { client.insertText(commit) }
        if let learning = update.learning { onLearn(learning) }
        if update.refreshMarkedText {
            let generation = session.candidateGeneration
            client.setMarkedText(session.markedText, focusedSegmentRange: session.focusedSegmentRange)
            guard generation == session.candidateGeneration, !session.markedText.isEmpty else { return }
            let marked = client.markedTextState
            guard generation == session.candidateGeneration else { return }
            if case .present = marked {
                trustsMarkedRange = true
            } else {
                trustsMarkedRange = false
            }
        }
    }
}
