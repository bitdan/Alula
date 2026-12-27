import AlulaConnection
import AlulaNotify
import AlulaProtocol
import AlulaSync
import UserNotifications

private let maxLength = 400

/// Shows and withdraws the notifications of the system. The connection ends soon after the app has left the
/// screen, so there are new ones only while it is open.
@LogicActor
final class SystemNotices: NoticeSink {
    /// One after the other: the system may still be asking the user, or adding a notification that is over by now.
    private var last: Task<Void, Never>?

    init() {
        // Whatever an earlier run left is not looked after any more.
        UNUserNotificationCenter.current().removeAllDeliveredNotifications()
    }

    func show(_ notice: SessionNotice) {
        then {
            // Asked when there is something to tell for the first time. The system remembers the answer.
            guard (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) == true else { return }
            try? await UNUserNotificationCenter.current().add(request(for: notice))
        }
    }

    func withdraw(_ place: SessionPlace) {
        let ids = [identifier(of: place)]
        then {
            let center = UNUserNotificationCenter.current()
            center.removePendingNotificationRequests(withIdentifiers: ids)
            center.removeDeliveredNotifications(withIdentifiers: ids)
        }
    }

    func show(_ notice: ReceivedNotice) {
        then {
            guard (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) == true else { return }
            try? await UNUserNotificationCenter.current().add(request(for: notice))
        }
    }

    func withdrawReceived(_ computer: String) {
        then {
            let center = UNUserNotificationCenter.current()
            center.removePendingNotificationRequests(withIdentifiers: [computer])
            center.removeDeliveredNotifications(withIdentifiers: [computer])
        }
    }

    private func then(_ step: @escaping @LogicActor () async -> Void) {
        last = Task { @LogicActor [last] in
            await last?.value
            await step()
        }
    }
}

private func request(for notice: SessionNotice) -> UNNotificationRequest {
    let content = UNMutableNotificationContent()
    let summary = summary(of: notice)
    let body = notice.card.map(describe) ?? summary
    content.title = notice.title.isEmpty ? summary : notice.title
    content.body = body
    if body != summary && !notice.title.isEmpty { content.subtitle = summary }
    content.sound = .default
    content.threadIdentifier = notice.place.computer
    content.userInfo = ["computer": notice.place.computer, "session": notice.place.session]
    return UNNotificationRequest(identifier: identifier(of: notice.place), content: content, trigger: nil)
}

private func request(for notice: ReceivedNotice) -> UNNotificationRequest {
    let content = UNMutableNotificationContent()
    content.title = text("notice_received", notice.name, notice.count)
    content.body = switch notice.latest {
    case .text(let words): String(words.prefix(maxLength))
    case .file(let name, _, _): safeFileName(name)
    case .unknown: ""
    }
    content.sound = .default
    content.threadIdentifier = notice.computer
    content.userInfo = ["computer": notice.computer]
    return UNNotificationRequest(identifier: notice.computer, content: content, trigger: nil)
}

private func identifier(of place: SessionPlace) -> String {
    "\(place.computer)/\(place.session)"
}

private func summary(of notice: SessionNotice) -> String {
    text("notice_\(notice.kind.rawValue)", agentName(notice.agent))
}

private func describe(_ card: CardContent) -> String {
    let detail = detail(of: card)
    let whole = detail.isEmpty ? title(of: card) : text("notice_detail", title(of: card), detail)
    return whole.count > maxLength ? "\(whole.prefix(maxLength))…" : whole
}

private func detail(of card: CardContent) -> String {
    switch card {
    case .command(let command, _, _): command
    case .files(_, let files): files.map(\.path).joined(separator: "\n")
    case .questions(let questions): questions.map(\.question).joined(separator: "\n")
    case .tool(let name, _): name
    case .delegation(let title, _, _, _, _): title
    // Such a command may hold secrets, and it needs a careful look in the app anyway.
    case .setup: ""
    case .permissions, .plan, .computer: ""
    }
}

/// Where a notification leads: to a session, or to the chat with the computer.
struct NoticePlace: Sendable {
    let computer: String
    let session: String?
}

/// Hears from the system when a notification is tapped, or comes while the app is open.
final class NoticeDelegate: NSObject, UNUserNotificationCenterDelegate {
    private let onOpen: @Sendable (NoticePlace) -> Void

    init(onOpen: @escaping @Sendable (NoticePlace) -> Void) {
        self.onOpen = onOpen
    }

    // Without this the system shows nothing over an open app.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list, .sound])
    }

    // Not the async one: the system wants to hear on the main thread that this is done.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let info = response.notification.request.content.userInfo
        if let computer = info["computer"] as? String {
            onOpen(NoticePlace(computer: computer, session: info["session"] as? String))
        }
        completionHandler()
    }
}

/// The user has turned notifications off for this app.
func areNoticesBlocked() async -> Bool {
    await withCheckedContinuation { waiting in
        UNUserNotificationCenter.current().getNotificationSettings { waiting.resume(returning: $0.authorizationStatus == .denied) }
    }
}
