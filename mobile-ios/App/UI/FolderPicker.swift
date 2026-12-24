import AlulaProtocol
import AlulaSync
import SwiftUI

/// Goes through the folders of the computer, one level at a time.
struct FolderPicker: View {
    /// A new one for every try, also for the same folder.
    private struct Wanted: Equatable {
        var path: String?
        var number = 0
    }

    let queue: LogicQueue
    let computer: Computer
    let onChoose: (Project) -> Void
    @State private var wanted = Wanted()
    @State private var answered: Wanted?
    @State private var failure: String?
    @State private var shown: Folders?
    @State private var query = ""

    var body: some View {
        let folders = shown?.folders ?? []
        let isLoading = answered != wanted
        List {
            Section {
                if folders.count >= searchedFrom { SearchRow(query: $query) }
                if let path = shown?.path, !path.isEmpty { ChoiceRow(label: text("parent_folder"), symbol: "arrow.turn.left.up") { open(shown?.parent) } }
                ForEach(folders.filter { matches(query, $0.name) }, id: \.path) { folder in
                    ChoiceRow(label: folder.name, symbol: "folder") { open(folder.path) }
                }
            } header: {
                Text(shown?.path ?? text("this_computer")).textCase(nil)
            } footer: {
                if isLoading {
                    Text("loading_short")
                } else if let failure {
                    Text(text(failure))
                } else if folders.isEmpty {
                    Text("no_folders")
                } else if shown?.more == true {
                    Text("more_folders")
                }
            }
            if shown == nil && !isLoading { Button("retry") { open(nil) } }
        }
        .safeAreaInset(edge: .bottom) {
            // A whole drive is not a project.
            if let path = shown?.path, shown?.parent != nil {
                Button { onChoose(Project(path: path, name: folderName(path))) } label: {
                    Text(text("use_folder", folderName(path))).lineLimit(1).frame(maxWidth: .infinity)
                }
                .buttonStyle(MainButtonStyle())
                .padding(16)
                .background(Color.appGrouped)
            }
        }
        .task(id: wanted) { await load() }
    }

    private func open(_ path: String?) {
        wanted = Wanted(path: path, number: wanted.number + 1)
    }

    private func load() async {
        let wanted = wanted
        let answer: Answer<Folders> = await queue.ask { [computer] in computer.getFolders(wanted.path, onResult: $0) }
        if Task.isCancelled { return }
        switch answer {
        case .got(let folders):
            shown = folders
            query = ""
            failure = nil
        case .failed(let result):
            failure = result == .refused(.notFound) ? "folder_failed" : describe(result)?.id
        }
        answered = wanted
    }
}
