import AlulaProtocol
import AlulaSync
import SwiftUI

// Lists to choose from, for a session that exists and for one that is about to start.

/// Longer lists can be searched.
let searchedFrom = 9

/// One of several to choose from.
struct ChoiceRow: View {
    let label: String
    var note = ""
    var isChosen = false
    var symbol: String?
    var isWarning = false
    let onChoose: () -> Void

    var body: some View {
        Button(action: onChoose) {
            HStack(spacing: 10) {
                if let symbol { Image(systemName: symbol).foregroundStyle(isWarning ? Color.appWarning : .appText) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(label).foregroundStyle(isWarning ? Color.appWarning : .appText)
                    if !note.isEmpty { Text(note).font(.footnote).foregroundStyle(Color.appMuted) }
                }
                .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
                if isChosen { Image(systemName: "checkmark").foregroundStyle(Color.appAccent) }
            }
            .contentShape(.rect)
        }
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}

/// Leads to a page where `value` can be changed.
struct ValueRow<Page: Hashable>: View {
    let label: String
    let value: String
    let page: Page
    var isWarning = false

    var body: some View {
        NavigationLink(value: page) {
            LabeledContent {
                Text(value).lineLimit(1).foregroundStyle(isWarning ? Color.appWarning : .appMuted)
            } label: {
                Text(label).foregroundStyle(Color.appText)
            }
        }
    }
}

struct ModeChoices: View {
    let modes: [PermissionMode]
    let current: String?
    let access: Access
    let onChoose: (PermissionMode) -> Void

    var body: some View {
        if modes.isEmpty {
            Text("no_modes").font(.footnote).foregroundStyle(Color.appMuted)
        } else {
            Section("mode") {
                ForEach(modes, id: \.id) { mode in
                    let isAllowed = mayUse(mode, access: access)
                    ChoiceRow(
                        label: mode.name,
                        note: mode.fullAuto && !isAllowed ? text("full_auto_needs_access") : note(of: mode),
                        isChosen: mode.id == current,
                        symbol: mode.fullAuto ? "exclamationmark.shield" : nil,
                        isWarning: mode.fullAuto
                    ) { onChoose(mode) }
                    .disabled(!isAllowed)
                }
            }
        }
    }

    private func note(of mode: PermissionMode) -> String {
        switch mode.id {
        case "default": text("mode_default")
        case "plan": text("mode_plan")
        case "acceptEdits", "accept-edits": text("mode_accept_edits")
        case "bypassPermissions", "full-access": text("mode_full_auto")
        case "read-only": text("mode_read_only")
        case "auto": text("mode_auto")
        case "config": text("mode_config")
        default: mode.fullAuto ? text("mode_full_auto") : ""
        }
    }
}

struct ModelChoices: View {
    let models: [Model]
    let current: String?
    let onChoose: (Model) -> Void
    @State private var query = ""

    var body: some View {
        if models.isEmpty {
            Text("models_loading").font(.footnote).foregroundStyle(Color.appMuted)
        } else {
            if models.count >= searchedFrom { SearchRow(query: $query) }
            let found = models.filter { matches(query, $0.name, $0.id) }
            if found.isEmpty { Text("nothing_found").foregroundStyle(Color.appMuted) }
            ForEach(found, id: \.id) { model in
                ChoiceRow(label: model.name, note: model.detail, isChosen: model.id == current) { onChoose(model) }
            }
        }
    }
}

struct EffortChoices: View {
    let efforts: [Effort]
    let current: String?
    let onChoose: (Effort) -> Void

    var body: some View {
        ForEach(efforts, id: \.id) { effort in
            ChoiceRow(label: effort.name, isChosen: effort.id == current) { onChoose(effort) }
        }
    }
}

struct SearchRow: View {
    @Binding var query: String

    var body: some View {
        HStack {
            Image(systemName: "magnifyingglass").foregroundStyle(Color.appMuted)
            TextField("search", text: $query).autocorrectionDisabled().textInputAutocapitalization(.never)
        }
    }
}

/// Whoever holds the phone may not be its owner, so full auto needs a face, a fingerprint or the passcode.
func confirmFullAuto(_ notice: Binding<Notice?>) async -> Bool {
    let result = await checkOwner(reason: text("full_auto_confirm_hint"))
    if result == .noPasscode { notice.wrappedValue = Notice(id: "full_auto_no_lock") }
    return result == .confirmed
}

/// With words, not only a sign: whoever sees it has to know that nothing will ask first.
struct FullAutoMark: View {
    var body: some View {
        Label("full_auto", systemImage: "exclamationmark.shield").labelStyle(CloseLabel()).fontWeight(.semibold).foregroundStyle(Color.appWarning).fixedSize()
    }

    private struct CloseLabel: LabelStyle {
        func makeBody(configuration: Configuration) -> some View {
            HStack(spacing: 3) {
                configuration.icon
                configuration.title
            }
        }
    }
}
