import Fava
import SwiftUI

// A real, hardcoded npub with a large follow list: Home always shows its follows' notes, and the
// app starts read-only as it.
private let seedNpub = "npub1l2vyh47mk2p0qlsku7hg0vn29faehy9hy34ygaclpn66ukqp3afqutajft"

let seed: PublicKey = {
    guard case .npub(let key) = try! decode(text: seedNpub) else { preconditionFailure("the seed is an npub") }
    return key
}()

/// Where the app keeps its files. The UI tests name their own directory (a path relative to Application Support, since the test runner cannot see the app's container on a device), so each run starts clean.
private let directory: URL = {
    let url = ProcessInfo.processInfo.environment["SHOWCASE_DATA_DIRECTORY"].map { URL(filePath: $0, relativeTo: URL.applicationSupportDirectory) }
        ?? URL.applicationSupportDirectory
    try! FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}()

/// The created key lives in this file; the library leaves where a key is kept to the app.
let keyFile = directory.appending(path: "private-key")

/// The signer in the key file, or why there is none. No file is a first launch; a file that cannot
/// be read or is not a key leaves the app read-only as the seed, and Account says why.
private let savedKey: (signer: LocalSigner?, problem: String?) = {
    let bytes: Data
    do {
        bytes = try Data(contentsOf: keyFile)
    } catch let error as CocoaError where error.code == .fileReadNoSuchFile {
        return (nil, nil)
    } catch {
        return (nil, "The saved key could not be read: \(error.localizedDescription)")
    }
    do {
        return (try LocalSigner.fromPrivateKeyBytes(bytes: bytes), nil)
    } catch {
        return (nil, "The saved key is not a private key: \(error.localizedDescription)")
    }
}()

/// What the app shows on Account when the key file exists and gave no signer.
let savedKeyProblem = savedKey.problem

@main
struct ShowcaseApp: App {
    let fava: Fava = {
        let indexers = ["wss://purplepag.es", "wss://relay.primal.net"].map { try! RelayUrl.parse(text: $0) }
        let contentRelays = ["wss://relay.damus.io", "wss://nos.lol"].map { try! RelayUrl.parse(text: $0) }
        let fava = try! FavaBuilder(
            jsonPublicationStore(directory: directory.appending(path: "publications").path),
            try! sqliteEventStore(path: directory.appending(path: "events.sqlite").path),
            FavaRelayPoolsBuilder(transport: webSocketTransport())
        )
        .routers([OutboxRouterBuilder(indexers: indexers).build(), fallbackRouter(relays: contentRelays)])
        .build()
        if let signer = savedKey.signer {
            fava.logIn(.signer(signer: signer.signer()))
        } else {
            fava.logIn(.readOnly(key: seed))
        }
        return fava
    }()

    var body: some Scene {
        WindowGroup { Tabs().environment(\.fava, fava) }
    }
}
