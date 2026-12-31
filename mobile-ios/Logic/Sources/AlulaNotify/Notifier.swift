import AlulaConnection
import AlulaProtocol
import AlulaSync

public enum NoticeKind: String, Sendable {
    case asking, failed, done
}

/// A session on one of the computers.
public struct SessionPlace: Hashable, Sendable {
    public let computer: String
    public let session: String

    public init(computer: String, session: String) {
        self.computer = computer
        self.session = session
    }
}

/// There is one for each session at most: a new one takes the place of the old one.
public struct SessionNotice: Equatable, Sendable {
    public let place: SessionPlace
    public let kind: NoticeKind
    public let agent: String
    public let title: String
    /// What it waits for, when it waits for something.
    public let card: CardContent?
}

/// What a computer has sent that the user has not seen yet. One for each computer.
public struct ReceivedNotice: Equatable, Sendable {
    public let computer: String
    public let name: String
    public let latest: TransferContent
    public let count: Int
}

@LogicActor
public protocol NoticeSink: AnyObject {
    func show(_ notice: SessionNotice)
    func withdraw(_ place: SessionPlace)
    func show(_ notice: ReceivedNotice)
    func withdrawReceived(_ computer: String)
}

/// What the user has in front of them. Nobody has to be told about that.
public enum InView: Equatable, Sendable {
    /// The list of the sessions, which says it all.
    case everything
    case only(SessionPlace)
    /// What went between this device and a computer.
    case chat(computer: String)
    /// The app is in the background.
    case nothing
}

/// Decides what to tell the user, from the sessions as they are now.
@LogicActor
public final class Notifier: PairedWatcher {
    private struct News: Equatable {
        let kind: NoticeKind
        let cards: [String]
        let resultAt: Int64?
    }

    private let paired: PairedComputers
    private let sink: any NoticeSink
    /// What was told already, or was in view.
    private var known: [SessionPlace: News] = [:]
    private var shown: [SessionPlace] = []
    /// What arrived last from each computer, of all that was told or in view.
    private var told: [String: Int64] = [:]
    private var shownReceived: Set<String> = []
    private var inView = InView.everything

    public init(paired: PairedComputers, sink: any NoticeSink) {
        self.paired = paired
        self.sink = sink
    }

    public func setInView(_ inView: InView) {
        self.inView = inView
        shown.filter(isInView).forEach(withdraw)
        shownReceived.filter(isChatInView).forEach(withdrawReceived)
        paired.state.computers.forEach(changed)
    }

    public func changed(_ computer: PairedComputer) {
        lookAtReceived(computer)
        let state = computer.computer.state
        // Without a connection these are the sessions from before it broke.
        if state.status != .online { return }
        var places: Set<SessionPlace> = []
        for local in state.sessions {
            let place = SessionPlace(computer: computer.id, session: local.key)
            places.insert(place)
            look(place, local, isPresent: state.isPresent)
        }
        dropAll(computer.id, except: places)
    }

    public func removed(_ id: String) {
        told[id] = nil
        withdrawReceived(id)
        dropAll(id, except: [])
    }

    /// Whoever sends something from the computer sits in front of it, so that does not matter here.
    private func lookAtReceived(_ computer: PairedComputer) {
        let id = computer.id
        let seen = paired.state.seenReceived[id] ?? 0
        let unseen = computer.computer.transfers.state.received.filter { $0.receivedOrder > seen }
        guard let latest = unseen.max(by: { $0.receivedOrder < $1.receivedOrder }) else { return withdrawReceived(id) }
        if latest.receivedOrder <= told[id] ?? 0 { return }
        told[id] = latest.receivedOrder
        if isChatInView(id) || !paired.state.settings.notifiesReceived { return }
        shownReceived.insert(id)
        sink.show(ReceivedNotice(computer: id, name: computer.computer.state.name, latest: latest.item.content, count: unseen.count))
    }

    private func isChatInView(_ computer: String) -> Bool {
        inView == .everything || inView == .chat(computer: computer)
    }

    private func withdrawReceived(_ computer: String) {
        if shownReceived.remove(computer) != nil { sink.withdrawReceived(computer) }
    }

    private func look(_ place: SessionPlace, _ local: LocalSession, isPresent: Bool) {
        let session = local.session
        guard !local.isGone, !session.muted, let kind = kind(of: session.state) else {
            known[place] = nil
            withdraw(place)
            return
        }
        let news = News(kind: kind, cards: session.cards.map(\.id), resultAt: kind == .asking ? nil : session.resultAt)
        if known[place] == news { return }
        // Whatever is still shown is about something else that is over.
        withdraw(place)
        let isInView = isInView(place)
        // Someone at the computer sees it there. If they leave without dealing with it, it is told then.
        if !isInView && isPresent && kind != .done { return }
        known[place] = news
        if isInView || isPresent || (kind == .done && (session.quietDone || !paired.state.settings.notifiesDone)) { return }
        shown.append(place)
        sink.show(SessionNotice(place: place, kind: kind, agent: session.agent, title: session.title, card: session.cards.first?.content))
    }

    private func isInView(_ place: SessionPlace) -> Bool {
        switch inView {
        case .everything: true
        case .nothing, .chat: false
        case .only(let only): only == place
        }
    }

    private func dropAll(_ computer: String, except: Set<SessionPlace>) {
        for place in Set(known.keys).union(shown) where place.computer == computer && !except.contains(place) {
            known[place] = nil
            withdraw(place)
        }
    }

    private func withdraw(_ place: SessionPlace) {
        guard let index = shown.firstIndex(of: place) else { return }
        shown.remove(at: index)
        sink.withdraw(place)
    }
}

private func kind(of state: SessionState) -> NoticeKind? {
    switch state {
    case .asking: .asking
    case .failed: .failed
    case .done: .done
    case .preparing, .running, .idle: nil
    }
}

/// An agent is at work and may need the user soon: worth keeping the device awake for.
public func isBusy(_ state: ComputerState) -> Bool {
    state.status == .online && state.sessions.contains { $0.session.state == .running || $0.session.state == .preparing }
}
