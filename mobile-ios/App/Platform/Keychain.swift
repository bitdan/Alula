import Foundation
import Security

struct KeychainError: Error {
    let status: OSStatus
}

/// Small secrets in the Keychain. They are readable once the device was unlocked after it started, so that
/// connections go on behind the lock screen, and never leave this device, not even in a backup.
struct Keychain: Sendable {
    let service: String

    /// Nil when there is none. Throws when the Keychain does not work now, which is something else.
    func read(_ name: String) throws(KeychainError) -> [UInt8]? {
        var query = item(name)
        query[kSecReturnData] = true
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = found as? Data else { throw KeychainError(status: status) }
        return [UInt8](data)
    }

    func write(_ name: String, _ secret: [UInt8]) throws(KeychainError) {
        remove(name)
        var attributes = item(name)
        attributes[kSecValueData] = Data(secret)
        attributes[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(attributes as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainError(status: status) }
    }

    /// Nil removes all of them.
    func remove(_ name: String?) {
        SecItemDelete(item(name) as CFDictionary)
    }

    private func item(_ name: String?) -> [CFString: Any] {
        var query: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: service]
        if let name { query[kSecAttrAccount] = name }
        return query
    }
}
