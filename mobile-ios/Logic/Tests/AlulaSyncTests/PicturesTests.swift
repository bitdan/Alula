import AlulaConnection
import Testing

@testable import AlulaProtocol
@testable import AlulaSync

private let host = "192.168.1.20:27866"
private let key = "claude:1"

/// A computer whose conversation has pictures, with the same tests as PicturesTest.kt.
@LogicActor
private final class Gallery {
    let world = World()
    let storage = MemoryStorage()
    let pictures: [[UInt8]]
    let id: String
    private(set) var tools: AppTools
    private(set) var paired: PairedComputers

    /// Those of pictures, in order: the id and the size.
    private(set) var asked: [String] = []
    private(set) var sent = 0
    var lost: String?
    var refuses = false
    var replacement: [UInt8]?
    var breaksAfter: Int?
    private var passed = 0
    /// What the app has said it has.
    private(set) var told: Int64 = 0

    init(_ pictures: [[UInt8]]) throws {
        self.pictures = pictures
        id = toBase64Url(world.computerKeys.publicKey)
        tools = AppTools(world)
        paired = PairedComputers(storage: storage, tools: tools, platform: .ios, appVersion: "0.2.0")
        world.hosts[host] = .answering
        world.onRequest = { [unowned self] in answer($0, JSONValue?($1).fields) }
        world.onSegment = { [unowned self] in if case .have(let count) = $1 { told = count } }
        let seed = #"{"computers":[{"id":"\#(id)","name":"PC","addresses":["\#(host)"]}],"selected":"\#(id)"}"#
        storage.stores[""] = ["computers": [UInt8](seed.utf8)]
        try open()
    }

    private func open() throws {
        try paired.load()
        world.pass()
        computer.openSession(key)
        world.pass()
    }

    func restartApp() throws {
        tools.kill()
        world.pass()
        tools = AppTools(world)
        paired = PairedComputers(storage: storage, tools: tools, platform: .ios, appVersion: "0.2.0")
        try open()
    }

    func goOffline() {
        world.hosts[host] = .refusing
        world.connections.forEach { $0.cut() }
        world.pass()
    }

    var computer: Computer {
        guard let paired = paired.state.computers.first else { preconditionFailure("Not paired") }
        return paired.computer
    }

    var fileConnections: Int { world.connections.count { $0.isForFiles } }

    func picture(_ index: Int) -> Picture {
        Picture(id: pictureId(pictures[index]), width: 4, height: 3, bytes: Int64(pictures[index].count))
    }

    func get(_ index: Int, _ size: PictureSize = .thumb) -> [PictureResult] {
        let results = Results()
        computer.getPicture(key, entry: "e0", picture(index), size) { results.all.append($0) }
        world.pass()
        return results.all
    }

    private func answer(_ from: Connection, _ request: [String: JSONValue]) {
        let args = request["args"].fields
        func respond(_ outcome: [String: JSONValue]) {
            try? from.send(.object(["t": .string("res"), "id": .string(request["id"].text)].merging(outcome) { one, _ in one }))
        }
        func reply(_ data: String) {
            respond(["ok": .bool(true), "data": (try? parseJson([UInt8](data.utf8))) ?? .null])
        }
        switch request["op"].text {
        case "hello":
            reply("""
            {"protocol":3,"epoch":"e","access":"operate","computer":{"name":"PC"},"images":{"count":6,"bytes":2097152},
            "sessions":[{"id":"s1","record":"\(key)","title":"t","agent":"claude","state":"idle"}]}
            """)
        case "session.open":
            let images = pictures.indices.map { #"{"image":"\#(picture($0).id)","width":4,"height":3,"bytes":\#(pictures[$0].count)}"# }
            reply("""
            {"gen":"g","rev":1,"reset":true,"more":false,
            "entries":[{"id":"e0","at":0,"rev":1,"kind":"user","text":"看","images":[\(images.joined(separator: ","))]}]}
            """)
        case "image.put":
            reply(#"{"have":\#(args["size"].count)}"#)
        case "message.send":
            sent += 1
            reply(#"{"as":"sent"}"#)
        case "media.get":
            #expect(from.isForFiles)
            #expect([args["session"].text, args["gen"].text, args["entry"].text] == ["s1", "g", "e0"])
            asked.append("\(args["image"].text.prefix(4)) \(args["size"].text)")
            guard let data = replacement ?? pictures.first(where: { pictureId($0) == args["image"].text }) else { return }
            if refuses {
                respond(["ok": .bool(false), "error": .object(["code": .string("not_found"), "message": .string("")])])
            } else if let lost {
                reply(#"{"why":"\#(lost)"}"#)
            } else {
                reply(#"{"bytes":\#(data.count),"type":"image/jpeg"}"#)
                give(from, data)
            }
        default:
            reply("{}")
        }
    }

    private func give(_ to: Connection, _ data: [UInt8]) {
        for start in stride(from: 0, to: data.count, by: 60_000) {
            let piece = Array(data[start..<min(start + 60_000, data.count)])
            to.send(segment: writeContent(piece))
            passed += piece.count
            if let after = breaksAfter, passed >= after {
                breaksAfter = nil
                return to.cut()
            }
        }
    }
}

@LogicActor
private final class Results {
    var all: [PictureResult] = []
    var progress: [Int] = []
}

@LogicActor
struct PicturesTests {
    @Test func sharesProgressAndChecksOriginalBeforeCaching() throws {
        let original = [UInt8](repeating: 7, count: 150_000)
        let gallery = try Gallery([original])
        for bad in [[UInt8](repeating: 0, count: 150_000), [0]] {
            gallery.replacement = bad
            #expect(gallery.get(0, .full) == [.failed])
            #expect(gallery.computer.keptPicture(gallery.picture(0), .full) == nil)
        }
        gallery.replacement = nil
        let first = Results()
        let second = Results()
        let cached = Results()
        @LogicActor func observe(_ results: Results) {
            gallery.computer.getPicture(key, entry: "e0", gallery.picture(0), .full, progress: { value in
                results.progress.append(value)
                if results === first && value == 40 { observe(second) }
            }) { results.all.append($0) }
        }
        observe(first)
        gallery.world.pass()
        #expect(first.progress == [0, 40, 80, 99])
        #expect(second.progress == [40, 80, 99])
        observe(cached)
        #expect(cached.progress.isEmpty)
        #expect(gallery.asked.count == 3)
        for results in [first, second, cached] { #expect(results.all == [.got(original)]) }
    }

    @Test func fetchesInOneConnectionAndKeepsWhatCame() throws {
        let large = (0..<700_000).map { UInt8($0 % 251) }
        let gallery = try Gallery([[1, 2, 3], large, [4]])
        let results = Results()
        // Asked for twice at the same time, it comes once.
        for index in [0, 1, 2, 0] { gallery.computer.getPicture(key, entry: "e0", gallery.picture(index), .thumb) { results.all.append($0) } }
        gallery.world.pass()
        #expect(gallery.asked.count == 3)
        #expect(results.all == [.got([1, 2, 3]), .got([1, 2, 3]), .got(large), .got([4])])
        #expect(gallery.fileConnections == 1)
        #expect(gallery.told >= 500_000, "says how far it is")

        // Offline and after a restart they are still here. What is not says why.
        gallery.goOffline()
        #expect(gallery.get(1) == [.got(large)])
        #expect(gallery.get(1, .full) == [.offline])
        try gallery.restartApp()
        #expect(gallery.get(2) == [.got([4])])
        #expect(gallery.asked.count == 3)
    }

    @Test func theOneLookedAtComesFirst() throws {
        let gallery = try Gallery((0..<8).map { [UInt8($0)] })
        for index in 0..<7 { gallery.computer.getPicture(key, entry: "e0", gallery.picture(index), .thumb) { _ in } }
        gallery.computer.getPicture(key, entry: "e0", gallery.picture(7), .full) { _ in }
        gallery.world.pass()
        #expect(gallery.asked.count == 8)
        #expect(gallery.asked.first == "\(gallery.picture(7).id.prefix(4)) full")
    }

    @Test func missingOriginalNeverUsesThumbnailAndOnlyItNeedsAnotherDownload() throws {
        let gallery = try Gallery([[1], [2], [3]])
        gallery.replacement = [9]
        #expect(gallery.get(1) == [.got([9])])
        gallery.replacement = nil

        #expect(gallery.get(0, .full) == [.got([1])])
        gallery.lost = "gone"
        #expect(gallery.get(1, .full) == [.missing(.gone)])
        #expect(gallery.computer.keptPicture(gallery.picture(1), .full) == nil)
        gallery.lost = nil
        #expect(gallery.get(2, .full) == [.got([3])])

        let before = gallery.asked.count
        for index in 0...2 {
            #expect(gallery.get(index, .full) == [.got([UInt8(index + 1)])])
        }
        #expect(Array(gallery.asked.dropFirst(before)) == ["\(gallery.picture(1).id.prefix(4)) full"])
    }

    @Test func saysWhyAPictureIsNotThere() throws {
        let gallery = try Gallery([[1]])
        gallery.lost = "gone"
        #expect(gallery.get(0) == [.missing(.gone)])
        gallery.lost = "something new"
        #expect(gallery.get(0) == [.missing(.broken)])
        gallery.refuses = true
        #expect(gallery.get(0) == [.failed])
        gallery.refuses = false
        gallery.lost = nil
        #expect(gallery.get(0) == [.got([1])])
    }

    @Test func aBrokenConnectionCanBeTriedAgain() throws {
        let gallery = try Gallery([[UInt8](repeating: 0, count: 200_000)])
        gallery.breaksAfter = 60_000
        #expect(gallery.get(0) == [.failed])
        #expect(gallery.get(0) == [.got(gallery.pictures[0])])
        // The connection does not stay open for nothing.
        gallery.world.pass(60_000)
        #expect(gallery.fileConnections == 0)
    }

    @Test func forwardingPreservesTheDraftAndRejectsUnavailableTargets() throws {
        let gallery = try Gallery([[1, 2, 3]])
        gallery.goOffline()
        let computer = gallery.computer
        let image = PreparedImage(data: [1, 2, 3], thumbnail: [9], width: 4, height: 3)
        computer.setDraft(key, "unfinished")
        computer.addQuote(key, "old quote")
        #expect(computer.addImages(key, [image]))
        let draft = computer.state.drafts[key]
        #expect(!computer.forwardMessage("missing", "text", images: []))
        #expect(!computer.forwardMessage(key, "text", images: Array(repeating: image, count: 7)))
        #expect(computer.state.outbox.isEmpty)
        #expect(computer.forwardMessage(key, "forwarded", images: [image]))
        #expect(computer.state.drafts[key] == draft)
        #expect(computer.state.outbox.first?.text == "forwarded")
        #expect(computer.state.outbox.first?.images.count == 1)
        #expect(computer.state.outbox.first?.images.first?.id != draft?.images.first?.id)
    }

    @Test func whatWasSentFromHereNeedsNoWayBack() throws {
        let photo = (0..<50_000).map { UInt8($0 % 7) }
        let gallery = try Gallery([photo])
        #expect(gallery.computer.addImages(key, [PreparedImage(data: photo, thumbnail: [9], width: 4, height: 3)]))
        gallery.goOffline()
        gallery.computer.sendDraft(key, "看", .queue, forImages: "看图")
        #expect(gallery.computer.state.outbox.first?.images.map(\.picture) == [gallery.picture(0)])
        #expect(gallery.get(0) == [.got(photo)], "while it waits")
        gallery.world.hosts[host] = .answering
        gallery.computer.retryNow()
        gallery.world.pass()
        #expect(gallery.sent == 1)
        #expect(gallery.get(0) == [.got(photo)], "once it has arrived")
        #expect(gallery.get(0, .full) == [.got(photo)])
        #expect(gallery.asked.isEmpty)
    }

    @Test func nothingIsLeftOfAForgottenComputer() throws {
        let gallery = try Gallery([[1]])
        _ = gallery.get(0)
        #expect(gallery.storage.stores[gallery.id]?.keys.contains { $0.hasPrefix("picture/") } == true)
        gallery.paired.forget(gallery.id)
        gallery.world.pass()
        #expect(gallery.storage.stores[gallery.id] == nil)
    }

    @Test func theOldestMakeRoom() {
        let storage = MemoryStorage()
        let store = storage.open("x")
        let four = [UInt8](repeating: 0, count: 4)
        let cache = PictureCache(store, space: 10)
        cache.add("a", .thumb, four)
        cache.add("b", .thumb, four)
        #expect(cache.read("a", .thumb) == four)
        cache.add("c", .thumb, four)
        #expect(cache.read("b", .thumb) == nil, "not used for the longest time")
        cache.add("d", .full, [UInt8](repeating: 0, count: 11))
        #expect(cache.read("d", .full) == nil, "too large to keep")

        let again = PictureCache(store, space: 10)
        again.restore()
        #expect(again.read("a", .thumb) == four)
        store.remove("picture/c/thumb")
        #expect(again.read("c", .thumb) == nil)
        #expect(store.read("picture/b/thumb") == nil)
    }
}
