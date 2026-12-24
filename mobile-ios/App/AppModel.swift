import AlulaConnection
import AlulaProtocol
import AlulaSync
import Foundation
import Network
import Observation
import UIKit

/// Lives as long as the app, so that closing a window ends no connection.
@MainActor
@Observable
final class AppModel {
    let queue = LogicQueue()
    private(set) var paired: PairedComputers?
    /// The Keychain did not work. It may after the device was unlocked.
    private(set) var loadFailed = false

    @ObservationIgnored private let monitor = NWPathMonitor()

    init() {
        Task {
            let paired = await makePaired(queue)
            self.paired = paired
            watchNetwork(paired)
            load()
        }
    }

    func load() {
        guard let paired else { return }
        Task {
            loadFailed = await queue.ask { answer in
                do {
                    try paired.load()
                    answer(false)
                } catch {
                    answer(true)
                }
            }
        }
    }

    func setForeground(_ isForeground: Bool) {
        guard let paired else { return }
        // Leaving saves what is new. The system waits for the end of it.
        let task = UIApplication.shared.beginBackgroundTask()
        Task {
            await queue.ask { answer in
                paired.setForeground(isForeground)
                answer(())
            }
            UIApplication.shared.endBackgroundTask(task)
        }
    }

    private func watchNetwork(_ paired: PairedComputers) {
        let queue = queue
        let last = LastNetwork()
        monitor.pathUpdateHandler = { path in
            let network = path.status == .satisfied ? path.availableInterfaces.first?.name ?? "" : nil
            queue.post { if last.change(to: network) { paired.setNetwork(network != nil) } }
        }
        monitor.start(queue: DispatchQueue(label: "network"))
    }
}

/// The system reports the same network several times.
@LogicActor
private final class LastNetwork {
    private var network: String?
    private var isFirst = true

    nonisolated init() {}

    /// The first network is no change: it was there all along.
    func change(to network: String?) -> Bool {
        defer {
            self.network = network
            isFirst = false
        }
        return isFirst ? network == nil : network != self.network
    }
}

@LogicActor
private func makePaired(_ queue: LogicQueue) -> PairedComputers {
    let folder = URL.applicationSupportDirectory.appending(path: "sealed")
    let storage = SealedStorage(folder: folder, keychain: Keychain(service: "io.github.bitdan.alula"))
    let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    return PairedComputers(storage: storage, tools: SystemTools(queue: queue), platform: .ios, appVersion: version)
}
