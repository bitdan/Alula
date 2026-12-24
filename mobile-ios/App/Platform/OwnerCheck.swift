import LocalAuthentication

enum OwnerCheck: Sendable {
    case confirmed
    case refused
    /// The device has no passcode, so nobody can be told apart from its owner.
    case noPasscode
}

/// Asks for a face, a fingerprint or the passcode, whichever the device has.
nonisolated func checkOwner(reason: String) async -> OwnerCheck {
    let context = LAContext()
    var problem: NSError?
    guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &problem) else {
        return problem?.code == LAError.passcodeNotSet.rawValue ? .noPasscode : .refused
    }
    let isOwner = try? await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)
    return isOwner == true ? .confirmed : .refused
}
