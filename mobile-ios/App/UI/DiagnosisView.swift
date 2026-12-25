import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

/// Which address of a computer leads to it, and what to do about the others.
struct DiagnosisView: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let id: String
    @State private var diagnosis: Diagnosis
    @State private var hasCopied = false
    @State private var written = ""
    @State private var problem: AddressProblem?
    /// The address the user is asked about.
    @State private var leaving: String?
    @Environment(\.scenePhase) private var phase

    init(queue: LogicQueue, paired: PairedComputers, id: String) {
        self.queue = queue
        self.paired = paired
        self.id = id
        _diagnosis = State(initialValue: Diagnosis(paired, id: id))
    }

    var body: some View {
        // Nothing to show once it was removed.
        if let item = paired.observed.state.computers.first(where: { $0.id == id }) {
            page(item)
        }
    }

    private func page(_ item: PairedComputer) -> some View {
        let computer = item.computer.observed
        let state = diagnosis.observed.state
        let verdict = judge(state, computer.status)
        let isFine = verdict == .connected || verdict == .works
        return List {
            Section {
                VStack(alignment: .leading, spacing: 4) {
                    Text(computer.name.isEmpty ? item.addresses.first ?? "" : computer.name).font(.footnote).foregroundStyle(Color.appMuted)
                    Text(describe(verdict, computer.status)).font(.headline).foregroundStyle(isFine ? Color.appOk : .appText)
                }
            }
            Section {
                ForEach(item.knownAddresses, id: \.address) { known in
                    CheckedAddress(
                        known: known,
                        isInUse: known.address == computer.address,
                        check: state.checks[known.address],
                        onRemove: item.addresses.count > 1 ? { leaving = known.address } : nil
                    )
                }
            } header: {
                Text("addresses")
            } footer: {
                Text("addresses_hint")
            }
            Section {
                Button("check_again", systemImage: "arrow.clockwise") { queue.post { [diagnosis] in diagnosis.start() } }
                Button(hasCopied ? "copied" : "copy_report", systemImage: "square.on.square") {
                    let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
                    let system = "\(UIDevice.current.systemName) \(UIDevice.current.systemVersion)"
                    UIPasteboard.general.string = report(item.knownAddresses, inUse: computer.address, status: computer.status, state: state, appVersion: version, system: system)
                    hasCopied = true
                }
            }
            .disabled(state.isChecking)
            Section {
                TextField("add_address", text: $written, prompt: Text(verbatim: "192.168.1.5"))
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    // Not a keyboard for numbers: IPv6 has letters too.
                    .keyboardType(.numbersAndPunctuation)
                    .onSubmit(add)
                if let problem { Text(describe(problem)).foregroundStyle(Color.appDanger) }
                Button("add_address", systemImage: "plus", action: add).disabled(written.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            } footer: {
                Text(text("add_address_hint", usualPort(item.knownAddresses, inUse: computer.address)))
            }
        }
        .navigationTitle("diagnosis")
        .navigationBarTitleDisplayMode(.inline)
        .alert(text("remove_address_confirm", leaving ?? ""), isPresented: Binding { leaving != nil } set: { if !$0 { leaving = nil } }, presenting: leaving) { address in
            Button("cancel", role: .cancel) {}
            Button("remove", role: .destructive) { queue.post { [diagnosis] in diagnosis.remove(address) } }
        }
        .onChange(of: state) { hasCopied = false }
        // Once more after a visit to another app, which is where a proxy is set up.
        .onChange(of: phase == .background, initial: true) { _, isAway in
            queue.post { [diagnosis] in if isAway { diagnosis.stop() } else { diagnosis.start() } }
        }
        .onChange(of: computer.address) { queue.post { [diagnosis] in diagnosis.refresh() } }
        .onChange(of: item.addresses) { queue.post { [diagnosis] in diagnosis.refresh() } }
        .onDisappear { queue.post { [diagnosis] in diagnosis.stop() } }
    }

    private func add() {
        let text = written
        Task {
            problem = await queue.ask { [diagnosis] answer in answer(diagnosis.add(text)) }
            if problem == nil { written = "" }
        }
    }
}

private struct CheckedAddress: View {
    let known: KnownAddress
    let isInUse: Bool
    /// Nil when it came only after the others were checked.
    let check: DiagnosisState.Check?
    /// Nil for the last one, which stays.
    let onRemove: (() -> Void)?

    var body: some View {
        HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 3) {
                Text(describe(known, isInUse: isInUse)).font(.footnote).foregroundStyle(isInUse ? Color.appAccent : .appMuted)
                Text(known.address).font(.subheadline.monospaced()).foregroundStyle(Color.appText)
                Text(words).font(.subheadline.weight(.semibold)).foregroundStyle(color)
                if let result = check?.result, let advice = advice(for: result.outcome, known, isLast: onRemove == nil) {
                    Text(advice).font(.subheadline).foregroundStyle(Color.appMuted)
                }
            }
            Spacer(minLength: 0)
            if let onRemove {
                Button(text("remove_address", known.address), systemImage: "xmark", action: onRemove)
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .foregroundStyle(Color.appMuted)
                    .frame(width: 44, height: 44)
            }
        }
    }

    private var words: String {
        switch check {
        case .done(let result): describe(result)
        case .checking: text("probe_checking")
        case nil: text("probe_not_checked")
        }
    }

    private var color: Color {
        guard let outcome = check?.result?.outcome else { return .appMuted }
        return outcome == .works ? .appOk : .appDanger
    }
}
