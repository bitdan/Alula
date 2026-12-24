import AlulaConnection

/// Hands work from the interface and the system to the logic, in the order of the calls. Tasks of their
/// own could overtake each other.
final class LogicQueue: Sendable {
    typealias Step = @LogicActor @Sendable () -> Void

    private let steps: AsyncStream<Step>.Continuation

    init() {
        let (stream, steps) = AsyncStream.makeStream(of: Step.self)
        self.steps = steps
        Task { @LogicActor in
            for await step in stream { step() }
        }
    }

    func post(_ step: @escaping Step) {
        steps.yield(step)
    }

    /// Runs `start` there and waits until it gives an answer, which it must do exactly once.
    func ask<Answer: Sendable>(_ start: @escaping @LogicActor @Sendable (@escaping @LogicActor (Answer) -> Void) -> Void) async -> Answer {
        await withCheckedContinuation { waiting in
            post { start { waiting.resume(returning: $0) } }
        }
    }
}
