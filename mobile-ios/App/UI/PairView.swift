import AlulaConnection
import AlulaProtocol
import AlulaSync
import AVFoundation
import SwiftUI

private let maxName = 60

/// Nothing is connected to before the user has seen the addresses and said yes.
struct PairView: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let onCancel: (() -> Void)?
    let onPaired: () -> Void
    @State private var link: PairingLink?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if let link {
                    ConfirmView(queue: queue, paired: paired, link: link, onCancel: { self.link = nil }, onPaired: onPaired)
                } else {
                    FindLinkView(onCancel: onCancel) { link = $0 }
                }
            }
            .frame(maxWidth: 520, alignment: .leading)
            .padding(20)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        // Pairing cannot be taken back halfway: the code works only once.
        .interactiveDismissDisabled(link != nil)
    }
}

private struct FindLinkView: View {
    let onCancel: (() -> Void)?
    let onFound: (PairingLink) -> Void
    @State private var pasted = ""
    @State private var isScanning = false
    @State private var error = ""

    var body: some View {
        Text("pair_title").font(.title.bold()).accessibilityAddTraits(.isHeader)
        Text("pair_intro").foregroundStyle(Color.appMuted)
        if isScanning {
            ScannerView(onFound: read) {
                isScanning = false
                error = "camera_failed"
            }
            .aspectRatio(1, contentMode: .fit)
            .clipShape(.rect(cornerRadius: 12))
            Button("cancel") { isScanning = false }
        } else if AVCaptureDevice.default(for: .video) != nil {
            Button("scan") {
                Task {
                    isScanning = await AVCaptureDevice.requestAccess(for: .video)
                    error = isScanning ? "" : "camera_denied"
                }
            }
            .buttonStyle(MainButtonStyle())
        }
        Text("paste").font(.footnote).foregroundStyle(Color.appMuted).padding(.top, 8)
        TextField("paste", text: $pasted, prompt: Text(verbatim: "alula://pair?…"))
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .keyboardType(.URL)
            .modifier(FieldFrame())
        ErrorText(key: error)
        HStack(spacing: 8) {
            Button("next") { read(pasted) }
                .buttonStyle(SideButtonStyle())
                .disabled(pasted.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            if let onCancel { Button("cancel", action: onCancel) }
        }
    }

    private func read(_ value: String) {
        isScanning = false
        pasted = ""
        do {
            onFound(try parsePairingLink(value))
        } catch {
            self.error = key(of: error)
        }
    }
}

private struct ConfirmView: View {
    /// What the interface needs to know. The connection stays with the logic.
    private enum Result {
        case paired
        case refused(ErrorCode)
        case unreachable
    }

    let queue: LogicQueue
    let paired: PairedComputers
    let link: PairingLink
    let onCancel: () -> Void
    let onPaired: () -> Void
    @State private var name = UIDevice.current.name
    @State private var isPairing = false
    @State private var error = ""

    var body: some View {
        Text("confirm_title").font(.title.bold()).accessibilityAddTraits(.isHeader)
        Text("addresses").font(.footnote).foregroundStyle(Color.appMuted)
        ForEach(link.addresses, id: \.self) { Text($0).font(.body.monospaced()) }
        Text("confirm_hint").foregroundStyle(Color.appMuted)
        Text("device_name").font(.footnote).foregroundStyle(Color.appMuted).padding(.top, 8)
        TextField("device_name", text: $name).modifier(FieldFrame())
        ErrorText(key: error)
        HStack(spacing: 8) {
            Button(isPairing ? "status_connecting" : "connect") { Task { await pair() } }.buttonStyle(MainButtonStyle()).disabled(isPairing)
            Button("cancel", action: onCancel).disabled(isPairing)
        }
    }

    private func pair() async {
        isPairing = true
        error = ""
        let trimmed = String(name.trimmingCharacters(in: .whitespacesAndNewlines).prefix(maxName))
        let deviceName = trimmed.isEmpty ? UIDevice.current.model : trimmed
        let result: Result = await queue.ask { [paired, link] answer in
            _ = paired.pair(link, deviceName: deviceName) { result in
                switch result {
                case .paired: answer(.paired)
                case .refused(let code): answer(.refused(code))
                case .unreachable: answer(.unreachable)
                }
            }
        }
        isPairing = false
        switch result {
        case .paired: onPaired()
        case .refused(let code): error = code == .pairFailed ? "pair_rejected" : "pair_failed"
        case .unreachable: error = "pair_unreachable"
        }
    }
}

private struct ErrorText: View {
    let key: String

    var body: some View {
        if !key.isEmpty { Text(text(key)).foregroundStyle(Color.appDanger) }
    }
}

private struct FieldFrame: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(12)
            .background(Color.appCard, in: .rect(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.appBorder))
    }
}
