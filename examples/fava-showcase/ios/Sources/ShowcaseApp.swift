import Fava
import SwiftUI

// A real, hardcoded npub with a large follow list: Home always shows its follows' notes, and the
// app starts read-only as it.
private let seedNpub = "npub1l2vyh47mk2p0qlsku7hg0vn29faehy9hy34ygaclpn66ukqp3afqutajft"

let seed: PublicKey = {
    guard case .npub(let key) = try! decode(text: seedNpub) else { preconditionFailure("the seed is an npub") }
    return key
}()

/// Where the app keeps its files. The UI tests name their own directory, so each run starts clean.
private let directory: URL = {
    let url = ProcessInfo.processInfo.environment["SHOWCASE_DATA_DIRECTORY"].map { URL(filePath: $0) }
        ?? URL.applicationSupportDirectory
    try! FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}()

/// The created key lives in this file; the library leaves where a key is kept to the app.
let keyFile = directory.appending(path: "private-key")

@main
struct ShowcaseApp: App {
    let fava: Fava = {
        let indexers = ["wss://purplepag.es", "wss://relay.primal.net"].map { try! RelayUrl.parse(text: $0) }
        let contentRelays = ["wss://relay.damus.io", "wss://nos.lol"].map { try! RelayUrl.parse(text: $0) }
        let fava = try! Fava(
            jsonPublicationStore(directory: directory.appending(path: "publications").path),
            try! sqliteEventStore(path: directory.appending(path: "events.sqlite").path),
            FavaRelayPoolsBuilder(transport: webSocketTransport()),
            [outboxRouter(indexers: indexers), fallbackRouter(relays: contentRelays)])
        if let key = try? Data(contentsOf: keyFile) {
            fava.logIn(.signer(signer: try! LocalSigner.fromPrivateKeyBytes(bytes: key).signer()))
        } else {
            fava.logIn(.readOnly(key: seed))
        }
        return fava
    }()

    var body: some Scene {
        WindowGroup { Tabs().environment(\.fava, fava) }
    }
}
