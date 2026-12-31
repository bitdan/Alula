import AlulaSync
import SwiftUI

enum SettingsPage: CaseIterable, Identifiable {
    case computers, notices, look, data, about

    var id: Self { self }

    var title: String {
        switch self {
        case .computers: "computers"
        case .notices: "notifications"
        case .look: "look"
        case .data: "data"
        case .about: "about"
        }
    }

    fileprivate var symbol: String {
        switch self {
        case .computers: "desktopcomputer"
        case .notices: "bell"
        case .look: "sun.max"
        case .data: "cylinder.split.1x2"
        case .about: "info.circle"
        }
    }

    fileprivate var color: Color {
        switch self {
        case .computers: Color(red: 0x0d / 255, green: 0x7f / 255, blue: 0x8f / 255)
        case .notices: Color(red: 0xc9 / 255, green: 0x3a / 255, blue: 0x3e / 255)
        case .look: Color(red: 0xb3 / 255, green: 0x62 / 255, blue: 0x0c / 255)
        case .data: Color(red: 0x3b / 255, green: 0x72 / 255, blue: 0xd9 / 255)
        case .about: Color(red: 0x8a / 255, green: 0x63 / 255, blue: 0xb8 / 255)
        }
    }
}

struct SettingsView: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let state: PairedState
    /// Nil is the first one, which leads to the others.
    @Binding var page: SettingsPage?
    let onAddComputer: () -> Void
    let onDiagnose: (String) -> Void

    var body: some View {
        if let page {
            List { content(page) }
                .modifier(SettingsStyle(title: page.title))
                .modifier(BackButton { self.page = nil })
        } else {
            List {
                ForEach(SettingsPage.allCases) { one in
                    Button { page = one } label: { PageRow(page: one, note: note(on: one)) }
                }
            }
            .modifier(SettingsStyle(title: "settings"))
        }
    }

    @ViewBuilder private func content(_ page: SettingsPage) -> some View {
        switch page {
        case .computers:
            ForEach(state.computers) { item in
                Section { DesktopUpdateCard(queue: queue, paired: item) }
                Section {
                    ComputerRow(item: item) {
                        queue.post { [paired] in paired.forget(item.id) }
                    } onDiagnose: {
                        onDiagnose(item.id)
                    }
                }
            }
            Section { Button("add_computer", systemImage: "plus", action: onAddComputer) }
        case .notices: NotificationSettings(queue: queue, paired: paired)
        case .look:
            Section("colors") {
                ForEach(ColorChoice.allCases, id: \.self) { one in
                    ChoiceRow(label: name(of: one), isChosen: one == state.settings.colors) { change { $0.colors = one } }
                }
            }
            Section("text_size") {
                ForEach(TextSize.allCases, id: \.self) { one in
                    ChoiceRow(label: text("text_\(one.rawValue)"), isChosen: one == state.settings.textSize) { change { $0.textSize = one } }
                }
            }
        case .data: DataSettings(queue: queue, paired: paired, state: state)
        case .about:
            Section {
                LabeledContent("version") { Text(verbatim: "Alula \(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")") }
            }
        }
    }

    private func change(_ change: @escaping @Sendable (inout PairedSettings) -> Void) {
        queue.post { [paired] in paired.changeSettings(change) }
    }

    private func note(on page: SettingsPage) -> String {
        switch page {
        case .computers:
            state.computers.map { one in
                let name = computerName(one)
                return one.computer.observed.status == .online ? "\(name) · \(text("status_online"))" : name
            }
            .joined(separator: "\n")
        case .notices: text("notifications_note")
        case .look: name(of: state.settings.colors)
        case .data: "\(text("load_pictures")) · \(text("load_\(state.settings.pictures.rawValue)"))"
        case .about: text("version")
        }
    }

    private func name(of colors: ColorChoice) -> String { text("colors_\(colors.rawValue)") }
}

private struct SettingsStyle: ViewModifier {
    let title: String

    func body(content: Content) -> some View {
        content.scrollContentBackground(.hidden).background(Color.appGrouped).navigationTitle(text(title))
    }
}

private struct PageRow: View {
    let page: SettingsPage
    let note: String

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: page.symbol)
                .font(.system(size: 16))
                .foregroundStyle(.white)
                .frame(width: 32, height: 32)
                .background(page.color, in: .rect(cornerRadius: 9))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(text(page.title)).foregroundStyle(Color.appText)
                Text(verbatim: note).font(.footnote).foregroundStyle(Color.appMuted)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(Color.appMuted).accessibilityHidden(true)
        }
        .contentShape(.rect)
    }
}

private struct DataSettings: View {
    let queue: LogicQueue
    let paired: PairedComputers
    let state: PairedState
    @State private var bytes = 0
    @State private var notice: Notice?
    @Environment(\.openURL) private var openURL

    var body: some View {
        Section {
            ForEach(PictureLoading.allCases, id: \.self) { one in
                ChoiceRow(label: text("load_\(one.rawValue)"), isChosen: one == state.settings.pictures) {
                    queue.post { [paired] in paired.changeSettings { $0.pictures = one } }
                }
            }
        } header: {
            Text("load_pictures")
        } footer: {
            Text("load_pictures_note")
        }
        Section {
            row("picture_cache", text("picture_cache_note", Int64(bytes).formatted(.byteCount(style: .file)))) {
                Button("clear_cache") { clear() }.disabled(bytes == 0)
            }
            row("browse_cache", text("browse_cache_note")) {
                Button("clear_cache") {
                    Task {
                        await PictureDecoder.shared.clearTransferThumbnails()
                        notice = Notice(id: "browse_cleared")
                    }
                }
            }
            row("received_files", text("received_files_note")) { Button("view") { openFiles() } }
        }
        .buttonStyle(SideButtonStyle())
        .notice($notice)
        .task(id: state.computers.map(\.id)) { await count() }
    }

    private func row(_ title: LocalizedStringKey, _ note: String, @ViewBuilder button: () -> some View) -> some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).foregroundStyle(Color.appText)
                Text(verbatim: note).font(.footnote).foregroundStyle(Color.appMuted)
            }
            Spacer(minLength: 0)
            button()
        }
    }

    private func count() async {
        bytes = await queue.ask { [paired] answer in answer(paired.state.computers.reduce(0) { $0 + $1.computer.pictureBytes }) }
    }

    private func clear() {
        Task {
            await queue.ask { [paired] answer in answer(paired.state.computers.forEach { $0.computer.clearPictures() }) }
            await count()
        }
    }

    /// The Files app opens a folder by its path.
    private func openFiles() {
        var place = URLComponents(url: .documentsDirectory, resolvingAgainstBaseURL: false)
        place?.scheme = "shareddocuments"
        guard let url = place?.url else { return }
        openURL(url) { isOpened in if !isOpened { notice = Notice(id: "transfer_folder") } }
    }
}

private struct ComputerRow: View {
    let item: PairedComputer
    let onRemove: () -> Void
    let onDiagnose: () -> Void
    @State private var isAsking = false

    var body: some View {
        let computer = item.computer.observed
        let name = computerName(item)
        let inUse = item.knownAddresses.filter { $0.address == computer.address }
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).foregroundStyle(Color.appText).lineLimit(1)
                    Text(describe(computer.status)).font(.footnote).foregroundStyle(Color.appMuted)
                }
                Spacer()
                Button("remove_computer", role: .destructive) { isAsking = true }.font(.footnote)
            }
            // The one in use comes first.
            ForEach(inUse + item.knownAddresses.filter { $0.address != computer.address }, id: \.address) {
                AddressRow(known: $0, isInUse: $0.address == computer.address)
            }
            Button("diagnosis", action: onDiagnose).font(.footnote.weight(.semibold))
        }
        // Otherwise a tap anywhere in the row presses both.
        .buttonStyle(.borderless)
        .alert("remove_computer", isPresented: $isAsking) {
            Button("cancel", role: .cancel) {}
            Button("remove_computer", role: .destructive, action: onRemove)
        } message: {
            Text(text("remove_confirm", name))
        }
    }
}

private struct AddressRow: View {
    let known: KnownAddress
    let isInUse: Bool

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(describe(known, isInUse: isInUse)).font(.footnote).foregroundStyle(isInUse ? Color.appAccent : Color.appMuted)
                Text(known.address).font(.footnote.monospaced()).foregroundStyle(Color.appText)
            }
            Spacer()
            Button { UIPasteboard.general.string = known.address } label: { Image(systemName: "square.on.square") }
                .accessibilityLabel(text("copy_address", known.address))
        }
    }
}
