import Testing

@testable import AlulaProtocol

struct PairingLinkTests {
    private let publicKey = [UInt8](repeating: 200, count: 32)
    private let secret = "AAECAwQFBgcICQoLDA0ODw"
    private var key: String { toBase64Url(publicKey) }

    @Test func readsAddressesIPv6AndEscapes() throws {
        let addresses = "192.168.1.5%3A27866%2C%5Bfd7a%3A%3A1%5D%3A27866"
        for start in ["alula://pair", "ALULA://Pair/"] {
            let link = try parsePairingLink(" \(start)?v=3&k=\(key)&s=\(secret)&a=\(addresses)&new=1\n")
            #expect(link.publicKey == publicKey)
            #expect(link.secret == secret)
            #expect(link.addresses == ["192.168.1.5:27866", "[fd7a::1]:27866"])
            #expect(!"\(link)".contains(secret))
        }
    }

    @Test func tellsApartOtherCodesNewerVersionsAndDamage() {
        func expect(_ error: PairingLinkError, _ text: String) {
            #expect(throws: error, "\(text)") { try parsePairingLink(text) }
        }
        expect(.notALink, "https://example.com")
        expect(.notALink, "")
        expect(.notALink, "alula://pair?")
        expect(.notALink, "alula://pairs?v=1")
        expect(.olderVersion, "alula://pair?v=1&k=\(key)")
        expect(.olderVersion, "alula://pair?v=2&k=\(key)")
        expect(.newerVersion, "alula://pair?v=4&k=\(key)")
        expect(.damaged, "alula://pair?k=\(key)&s=\(secret)&a=a:1")
        expect(.damaged, "alula://pair?v=3&k=\(key.dropFirst())&s=\(secret)&a=a:1")
        expect(.damaged, "alula://pair?v=3&k=\(key)&s=\(secret.dropFirst())&a=a:1")
        expect(.damaged, "alula://pair?v=3&k=\(key)&s=\(secret)")
        expect(.damaged, "alula://pair?v=3&k=\(key)&s=\(secret)&a=" + Array(repeating: "a:1", count: 9).joined(separator: ","))
        expect(.damaged, "alula://pair?v=3&k=\(key)&s=\(secret)&a=%E0%A4%A")
        expect(.damaged, "alula://pair?v=3&k=\(key)&s=\(secret)&a=a:1&new=%FF")
    }

    @Test func acceptsOnlyHostAndPort() {
        for address in ["pc.local:1", "10.0.0.1:65535", "[::1]:27866", "[fe80::1%wlan0]:27866"] {
            #expect(isAddress(address), "\(address)")
        }
        for address in ["10.0.0.1", "a@b:1", "a/b:1", "a:0", "a:70000", "::1:5", "a:1/x", "a:1\n", "a:١", ""] {
            #expect(!isAddress(address), "\(address)")
        }
    }

    @Test func roundTripsBase64Url() {
        #expect(toBase64Url([0, 97, 194]) == "AGHC")
        #expect(toBase64Url([251, 255]) == "-_8")
        for length in 0..<40 {
            let bytes = (0..<length).map { UInt8(truncatingIfNeeded: $0 * 97 + length) }
            #expect(fromBase64Url(toBase64Url(bytes)) == bytes)
        }
        for text in ["A", "AB", "AA==", "AA A", "+/8", "中"] { #expect(fromBase64Url(text) == nil, "\(text)") }
    }

    @Test func knowsTailscaleAddresses() {
        let yes = ["100.64.0.1:1", "100.127.255.255:1", "[fd7a:115c:a1e0::1]:1", "[FD7A:115C:A1E0:ab12::1]:1"]
        let no = ["100.63.0.1:1", "100.128.0.1:1", "192.168.1.5:1", "[fd7a:115c:a1e1::1]:1", "[fd00::5]:1", "100.64.example:1", "pc:1"]
        #expect((yes + no).filter(isTailscale) == yes)
    }
}
