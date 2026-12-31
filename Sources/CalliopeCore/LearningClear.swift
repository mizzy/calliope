public final class LearningClear {
    private var pending = false
    private var inFlight = false
    private var generation = 0
    private let send: (@escaping (Result<EmptyResult, ServerError>) -> Void) -> Void
    private let log: (ServerEvent) -> Void

    public init(
        send: @escaping (@escaping (Result<EmptyResult, ServerError>) -> Void) -> Void,
        log: @escaping (ServerEvent) -> Void
    ) {
        self.send = send
        self.log = log
    }

    public func clear() {
        pending = true
        sendClear()
    }

    public func serverReady() {
        guard pending, !inFlight else { return }
        sendClear()
    }

    private func sendClear() {
        generation += 1
        let request = generation
        inFlight = true
        send { [weak self] result in
            guard let self else { return }
            if case .failure = result { self.log(.learningClearFailed) }
            guard self.generation == request else { return }
            self.inFlight = false
            switch result {
            case .success: self.pending = false
            case .failure: break
            }
        }
    }
}
