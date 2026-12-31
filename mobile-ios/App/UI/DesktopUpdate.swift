import AlulaProtocol
import AlulaSync
import SwiftUI

struct DesktopUpdateCard: View {
    let queue: LogicQueue
    let paired: PairedComputer
    @State private var update: DesktopUpdate?
    @State private var dialog = ""
    @State private var command = ("", "")
    @State private var request = 0
    @State private var message = ""
    @State private var loading = false
    @State private var pending = ""

    private var key: String { "desktop-update." + paired.id }
    private var online: Bool { paired.computer.observed.status == .online }
    private var state: String {
        if !pending.isEmpty { return "restarting" }
        return online ? update?.state ?? "checking" : "offline"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label("du_title", systemImage: "desktopcomputer").font(.headline)
                Spacer()
                Button("du_check") { send("check") }.disabled(!online || loading)
            }
            if let update, !update.current.isEmpty {
                HStack {
                    Text("v" + update.current).foregroundStyle(.secondary)
                    if !update.target.isEmpty { Text("→  v" + update.target).font(.title3.bold()) }
                }
            }
            Text(message.isEmpty ? text("du_" + state) + (state == "downloading" ? " \(update?.progress ?? "")%" : "") : message)
                .font(.subheadline).foregroundStyle(.secondary)
            if let update, !update.notes.isEmpty {
                Text("du_notes").font(.subheadline.bold())
                Text(verbatim: update.notes).font(.footnote)
            }
            if let update, !update.target.isEmpty, ["found", "ready", "busy"].contains(state) {
                if paired.computer.observed.access == .fullAuto {
                    Button { dialog = update.target } label: {
                        Text("du_install").frame(maxWidth: .infinity)
                    }.buttonStyle(.borderedProminent).disabled(loading)
                } else {
                    Text("du_access").font(.footnote)
                }
            }
        }
        .buttonStyle(.borderless)
        .padding(.vertical, 8)
        .alert("du_install", isPresented: Binding(get: { !dialog.isEmpty }, set: { if !$0 { dialog = "" } }),
               presenting: dialog) { target in
            Button("du_install") { send("prepare", target) }
            Button("cancel", role: .cancel) {}
        } message: { target in
            Text(computerName(paired) + " · v" + target + "\n" + text("du_confirm"))
        }
        .task(id: "\(online)-\(request)") { await poll() }
    }

    private func send(_ action: String, _ target: String = "") {
        command = (action, target)
        request += 1
    }

    private func track(_ target: String) {
        pending = target
        UserDefaults.standard.set(target, forKey: key)
        UserDefaults.standard.set(Date(), forKey: key + ".time")
    }

    private func poll() async {
        var (action, confirmed) = command
        command = ("", "")
        if !online { dialog = "" }
        pending = UserDefaults.standard.string(forKey: key) ?? ""
        loading = true
        message = ""
        defer { if !Task.isCancelled { loading = false } }
        for index in 0...600 {
            if Task.isCancelled { return }
            if !pending.isEmpty {
                let started = UserDefaults.standard.object(forKey: key + ".time") as? Date ?? .distantPast
                if Date().timeIntervalSince(started) > 120 {
                    message = text("du_timeout")
                    track("")
                    return
                }
            } else if !online { return }
            if online {
                if action == "restart" { track(confirmed) }
                let sent = action.isEmpty ? "status" : action
                let target = ["restart", "prepare"].contains(sent) ? confirmed : ""
                let answer: Answer<DesktopUpdate> = await queue.ask { [computer = paired.computer] in
                    computer.desktopUpdate(action: sent, target: target, onResult: $0)
                }
                if Task.isCancelled { return }
                action = "status"
                switch answer {
                case .failed(let result):
                    if sent == "restart" && result != .lost { track("") }
                    if pending.isEmpty {
                        message = fullReason(of: result)
                        return
                    }
                case .got(let value):
                    update = value
                    if !pending.isEmpty {
                        if value.current == pending {
                            track("")
                            message = text("du_success")
                            return
                        }
                        if sent == "restart" && value.state != "restarting" {
                            track("")
                            return
                        }
                    } else if !confirmed.isEmpty {
                        guard value.target == confirmed, ["downloading", "ready"].contains(value.state) else { return }
                        if value.state == "ready" {
                            action = "restart"
                            continue
                        }
                    } else if !["checking", "downloading"].contains(value.state) {
                        guard ["found", "ready"].contains(value.state), value.notes.isEmpty, index < 6 else { return }
                        loading = false
                    }
                }
            }
            do { try await Task.sleep(for: .milliseconds(1500)) } catch { return }
        }
        message = text("du_timeout")
    }
}
