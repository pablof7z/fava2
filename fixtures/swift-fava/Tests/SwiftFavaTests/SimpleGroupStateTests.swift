import Darwin
import Fava
import Foundation
import Network
import XCTest

// MARK: - Loopback Scripted WebSocket Relay

private final class LockedBox<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Value

    init(_ value: Value) {
        self.value = value
    }

    @discardableResult
    func withLock<R>(_ body: (inout Value) -> R) -> R {
        lock.lock()
        defer { lock.unlock() }
        return body(&value)
    }
}

private func eventWireObject(_ event: Event) -> [String: Any] {
    [
        "id": event.id().toHex(),
        "pubkey": event.pubkey().toHex(),
        "created_at": event.createdAt(),
        "kind": event.kind(),
        "tags": event.tags(),
        "content": event.content(),
        "sig": event.sig()?.toHex() ?? "",
    ]
}

private func jsonText(_ object: Any) -> String {
    let data = try! JSONSerialization.data(withJSONObject: object, options: [.fragmentsAllowed])
    return String(decoding: data, as: UTF8.self)
}

/// Minimal loopback WebSocket Nostr relay over Apple's `Network` framework for deterministic,
/// zero-polling state-read tests (populated, empty, absent, `CLOSED`, live pushes, reconnects).
private final class ScriptedRelay: @unchecked Sendable {
    struct StoredEvent: Sendable {
        let kind: UInt16
        let dTag: String?
        let json: String
    }

    struct OpenSub: Sendable {
        let id: String
        let kinds: Set<UInt16>
        let dTags: Set<String>
    }

    struct State: Sendable {
        var stored: [StoredEvent] = []
        var closeReason: String? = nil
        var holdNextEose: Bool = false
        var heldEose: [(ObjectIdentifier, String)] = []
        var connections: [ObjectIdentifier: NWConnection] = [:]
        var subscriptions: [ObjectIdentifier: [String: OpenSub]] = [:]
        var connectCount: Int = 0
        var reqCount: Int = 0
    }

    let port: UInt16
    let urlString: String
    let relayUrl: RelayUrl

    private let queue = DispatchQueue(label: "test.simple-groups.scripted-relay")
    private let listener: NWListener
    private let state = LockedBox(State())

    init() throws {
        let wsOptions = NWProtocolWebSocket.Options()
        wsOptions.autoReplyPing = true
        let params = NWParameters.tcp
        params.defaultProtocolStack.applicationProtocols.insert(wsOptions, at: 0)
        params.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: .any)

        let listener = try NWListener(using: params)
        self.listener = listener

        let ready = DispatchSemaphore(value: 0)
        let listenerError = LockedBox<Error?>(nil)
        listener.stateUpdateHandler = { newState in
            switch newState {
            case .ready:
                ready.signal()
            case .failed(let error):
                listenerError.withLock { $0 = error }
                ready.signal()
            default:
                break
            }
        }
        let queue = self.queue
        let state = self.state
        listener.newConnectionHandler = { connection in
            Self.accept(connection, queue: queue, state: state)
        }
        listener.start(queue: queue)
        ready.wait()

        if let error = listenerError.withLock({ $0 }) {
            listener.cancel()
            throw error
        }
        guard let boundPort = listener.port?.rawValue else {
            listener.cancel()
            throw POSIXError(.EADDRNOTAVAIL)
        }
        self.port = boundPort
        self.urlString = "ws://127.0.0.1:\(boundPort)"
        self.relayUrl = try RelayUrl.parse(text: self.urlString)
    }

    var connectCount: Int {
        state.withLock { $0.connectCount }
    }

    var reqCount: Int {
        state.withLock { $0.reqCount }
    }

    func setStored(_ events: [Event]) {
        let entries = events.map { Self.encode($0) }
        state.withLock { $0.stored = entries }
    }

    func setCloseReason(_ reason: String?) {
        state.withLock { $0.closeReason = reason }
    }

    func setHoldNextEose(_ hold: Bool) {
        state.withLock { $0.holdNextEose = hold }
    }

    func push(_ event: Event) {
        let entry = Self.encode(event)
        let targets: [(NWConnection, String)] = state.withLock { s in
            s.stored.append(entry)
            var out: [(NWConnection, String)] = []
            for (connId, subs) in s.subscriptions {
                guard let conn = s.connections[connId] else { continue }
                for (_, sub) in subs where Self.matches(entry, sub) {
                    out.append((conn, sub.id))
                }
            }
            return out
        }
        for (conn, subId) in targets {
            Self.sendText("[\"EVENT\",\(jsonText(subId)),\(entry.json)]", on: conn)
        }
    }

    func releaseHeldEose() {
        let toSend: [(NWConnection, String)] = state.withLock { s in
            s.holdNextEose = false
            let pending = s.heldEose
            s.heldEose.removeAll()
            return pending.compactMap { connId, subId in
                guard let conn = s.connections[connId] else { return nil }
                return (conn, subId)
            }
        }
        for (conn, subId) in toSend {
            Self.sendText(jsonText(["EOSE", subId]), on: conn)
        }
    }

    func dropClientConnections() {
        let conns: [NWConnection] = state.withLock { s in
            let active = Array(s.connections.values)
            s.connections.removeAll()
            s.subscriptions.removeAll()
            s.heldEose.removeAll()
            return active
        }
        for conn in conns {
            conn.forceCancel()
        }
    }

    func stop() {
        dropClientConnections()
        listener.cancel()
    }

    private static func encode(_ event: Event) -> StoredEvent {
        let dTag = event.tags().first { $0.count >= 2 && $0[0] == "d" }?[1]
        return StoredEvent(kind: event.kind(), dTag: dTag, json: jsonText(eventWireObject(event)))
    }

    private static func matches(_ entry: StoredEvent, _ sub: OpenSub) -> Bool {
        if !sub.kinds.isEmpty && !sub.kinds.contains(entry.kind) { return false }
        if !sub.dTags.isEmpty {
            guard let d = entry.dTag, sub.dTags.contains(d) else { return false }
        }
        return true
    }

    private static func accept(_ connection: NWConnection, queue: DispatchQueue, state: LockedBox<State>) {
        let connId = ObjectIdentifier(connection)
        state.withLock {
            $0.connectCount += 1
            $0.connections[connId] = connection
            $0.subscriptions[connId] = [:]
        }
        connection.stateUpdateHandler = { newState in
            switch newState {
            case .failed, .cancelled:
                Self.removeConnection(connId, state: state)
            default:
                break
            }
        }
        connection.start(queue: queue)
        Self.receiveLoop(connection, connId: connId, state: state)
    }

    private static func removeConnection(_ connId: ObjectIdentifier, state: LockedBox<State>) {
        state.withLock {
            $0.connections.removeValue(forKey: connId)
            $0.subscriptions.removeValue(forKey: connId)
            $0.heldEose.removeAll { $0.0 == connId }
        }
    }

    private static func receiveLoop(_ connection: NWConnection, connId: ObjectIdentifier, state: LockedBox<State>) {
        connection.receiveMessage { data, context, _, error in
            if error != nil {
                Self.removeConnection(connId, state: state)
                return
            }
            if let metadata = context?.protocolMetadata(definition: NWProtocolWebSocket.definition) as? NWProtocolWebSocket.Metadata {
                if metadata.opcode == .close {
                    connection.cancel()
                    Self.removeConnection(connId, state: state)
                    return
                }
            }
            if let data, !data.isEmpty {
                Self.handleMessage(data, on: connection, connId: connId, state: state)
            }
            Self.receiveLoop(connection, connId: connId, state: state)
        }
    }

    private static func handleMessage(_ data: Data, on connection: NWConnection, connId: ObjectIdentifier, state: LockedBox<State>) {
        guard let array = try? JSONSerialization.jsonObject(with: data) as? [Any],
              let verb = array.first as? String
        else { return }

        switch verb {
        case "REQ":
            guard array.count >= 3, let subId = array[1] as? String else { return }
            var kinds = Set<UInt16>()
            var dTags = Set<String>()
            for rawFilter in array.dropFirst(2) {
                guard let filter = rawFilter as? [String: Any] else { continue }
                if let ks = filter["kinds"] as? [NSNumber] {
                    for k in ks { kinds.insert(k.uint16Value) }
                }
                if let ds = filter["#d"] as? [String] {
                    for d in ds { dTags.insert(d) }
                }
            }
            let openSub = OpenSub(id: subId, kinds: kinds, dTags: dTags)
            let decision: (closeReason: String?, matching: [StoredEvent], holdEose: Bool) = state.withLock { s in
                s.reqCount += 1
                if let reason = s.closeReason {
                    return (reason, [], false)
                }
                s.subscriptions[connId, default: [:]][subId] = openSub
                let matching = s.stored.filter { Self.matches($0, openSub) }
                if s.holdNextEose {
                    s.heldEose.append((connId, subId))
                }
                return (nil, matching, s.holdNextEose)
            }
            if let reason = decision.closeReason {
                Self.sendText(jsonText(["CLOSED", subId, reason]), on: connection)
                return
            }
            for entry in decision.matching {
                Self.sendText("[\"EVENT\",\(jsonText(subId)),\(entry.json)]", on: connection)
            }
            if !decision.holdEose {
                Self.sendText(jsonText(["EOSE", subId]), on: connection)
            }

        case "CLOSE":
            guard array.count >= 2, let subId = array[1] as? String else { return }
            state.withLock {
                $0.subscriptions[connId]?.removeValue(forKey: subId)
                $0.heldEose.removeAll { $0.0 == connId && $0.1 == subId }
            }

        default:
            break
        }
    }

    private static func sendText(_ text: String, on connection: NWConnection) {
        let metadata = NWProtocolWebSocket.Metadata(opcode: .text)
        let context = NWConnection.ContentContext(identifier: "text", metadata: [metadata])
        connection.send(content: Data(text.utf8), contentContext: context, isComplete: true, completion: .idempotent)
    }
}

/// Allocates and immediately closes a loopback TCP port so connecting to it fails deterministically.
private func allocateRefusedLoopbackPort() throws -> UInt16 {
    let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
    guard fd >= 0 else { throw POSIXError(.EIO) }
    defer { Darwin.close(fd) }
    var addr = sockaddr_in()
    addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = 0
    addr.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))
    let bindResult = withUnsafePointer(to: &addr) { ptr in
        ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
            Darwin.bind(fd, sockPtr, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
    }
    guard bindResult == 0 else { throw POSIXError(.EADDRNOTAVAIL) }
    var bound = sockaddr_in()
    var len = socklen_t(MemoryLayout<sockaddr_in>.size)
    let nameResult = withUnsafeMutablePointer(to: &bound) { ptr in
        ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
            Darwin.getsockname(fd, sockPtr, &len)
        }
    }
    guard nameResult == 0 else { throw POSIXError(.EIO) }
    return UInt16(bigEndian: bound.sin_port)
}

// MARK: - Tests

@MainActor
final class SimpleGroupStateTests: XCTestCase {
    private var directories: [URL] = []
    private var relays: [ScriptedRelay] = []

    override func tearDown() async throws {
        for relay in relays { relay.stop() }
        relays.removeAll()
        for directory in directories { try? FileManager.default.removeItem(at: directory) }
        directories.removeAll()
    }

    private func makeFava() throws -> Fava {
        let directory = try makeDirectory()
        directories.append(directory)
        return try appFava(in: directory, routers: [])
    }

    private func makeRelay() throws -> ScriptedRelay {
        let relay = try ScriptedRelay()
        relays.append(relay)
        return relay
    }

    func testFromEventDecodersExposeAllFieldsAndRejectInvalidEvents() async throws {
        let relaySigner = LocalSigner.generate()
        let alice = LocalSigner.generate().publicKey()
        let bob = LocalSigner.generate().publicKey()

        let metaEvent = await signTestEvent(
            signer: relaySigner,
            kind: 39000,
            createdAt: 100,
            tags: [
                ["d", "pizza"],
                ["name", "Pizza Lovers"],
                ["picture", "https://example.com/pic.png"],
                ["banner", "https://example.com/banner.png"],
                ["about", "Best slices"],
                ["private"],
                ["restricted"],
                ["hidden"],
                ["closed"],
                ["livekit"],
                ["supported_kinds", "9", "bad", "11"],
                ["parent", "food"],
                ["child", "neapolitan"],
                ["child", "sicilian"],
                ["x", "unknown-kept"],
            ],
            content: ""
        )
        let meta = try XCTUnwrap(SimpleGroupMetadata.fromEvent(metaEvent))
        XCTAssertEqual(meta.eventId(), metaEvent.id())
        XCTAssertEqual(meta.relayPubkey(), relaySigner.publicKey())
        XCTAssertEqual(meta.id(), "pizza")
        XCTAssertEqual(meta.name(), "Pizza Lovers")
        XCTAssertEqual(meta.picture(), "https://example.com/pic.png")
        XCTAssertEqual(meta.banner(), "https://example.com/banner.png")
        XCTAssertEqual(meta.about(), "Best slices")
        XCTAssertTrue(meta.isPrivate())
        XCTAssertTrue(meta.isRestricted())
        XCTAssertTrue(meta.isHidden())
        XCTAssertTrue(meta.isClosed())
        XCTAssertTrue(meta.isLivekit())
        XCTAssertEqual(meta.supportedKinds(), [9, 11])
        XCTAssertEqual(meta.parent(), "food")
        XCTAssertEqual(meta.children(), ["neapolitan", "sicilian"])
        XCTAssertTrue(meta.tags().contains(["x", "unknown-kept"]))
        XCTAssertNil(SimpleGroupAdmins.fromEvent(metaEvent))
        XCTAssertNil(SimpleGroupMembers.fromEvent(metaEvent))

        let adminsEvent = await signTestEvent(
            signer: relaySigner,
            kind: 39001,
            createdAt: 100,
            tags: [
                ["d", "pizza"],
                ["p", "invalid-hex", "ignored"],
                ["p", alice.toHex(), "", "mod", "", "janitor"],
                ["p", bob.toHex(), ""],
            ],
            content: ""
        )
        let admins = try XCTUnwrap(SimpleGroupAdmins.fromEvent(adminsEvent))
        XCTAssertEqual(admins.eventId(), adminsEvent.id())
        XCTAssertEqual(admins.relayPubkey(), relaySigner.publicKey())
        XCTAssertEqual(admins.admins(), [
            SimpleGroupAdmin(pubkey: alice, roles: ["mod", "janitor"]),
            SimpleGroupAdmin(pubkey: bob, roles: []),
        ])
        XCTAssertNil(SimpleGroupMetadata.fromEvent(adminsEvent))

        let emptyMembersEvent = await signTestEvent(
            signer: relaySigner,
            kind: 39002,
            createdAt: 100,
            tags: [["d", "pizza"]],
            content: ""
        )
        let emptyMembers = try XCTUnwrap(SimpleGroupMembers.fromEvent(emptyMembersEvent))
        XCTAssertEqual(emptyMembers.eventId(), emptyMembersEvent.id())
        XCTAssertEqual(emptyMembers.relayPubkey(), relaySigner.publicKey())
        XCTAssertTrue(emptyMembers.members().isEmpty)

        let missingD = await signTestEvent(
            signer: relaySigner,
            kind: 39000,
            createdAt: 100,
            tags: [["name", "No Group Id"]],
            content: ""
        )
        XCTAssertNil(SimpleGroupMetadata.fromEvent(missingD))
    }

    func testOneShotPerRelayReadsDistinguishPopulatedEmptyAbsentAndBypassStaleCache() async throws {
        let relayA = try makeRelay()
        let relayB = try makeRelay()
        let fava = try makeFava()

        let signerA = LocalSigner.generate()
        let signerB = LocalSigner.generate()
        let alice = LocalSigner.generate().publicKey()
        let bob = LocalSigner.generate().publicKey()

        let metaA = await signTestEvent(
            signer: signerA,
            kind: 39000,
            createdAt: 100,
            tags: [
                ["d", "pizza"],
                ["name", "Relay A Pizza"],
                ["about", "Wood fired"],
                ["private"],
            ],
            content: ""
        )
        let adminsA = await signTestEvent(
            signer: signerA,
            kind: 39001,
            createdAt: 100,
            tags: [
                ["d", "pizza"],
                ["p", alice.toHex(), "", "founder"],
            ],
            content: ""
        )
        let membersA = await signTestEvent(
            signer: signerA,
            kind: 39002,
            createdAt: 100,
            tags: [
                ["d", "pizza"],
                ["p", alice.toHex()],
                ["p", bob.toHex()],
            ],
            content: ""
        )
        relayA.setStored([metaA, adminsA, membersA])

        // Relay B has present-empty admins & members events, and no metadata event (absent).
        let emptyAdminsB = await signTestEvent(
            signer: signerB,
            kind: 39001,
            createdAt: 100,
            tags: [["d", "pizza"]],
            content: ""
        )
        let emptyMembersB = await signTestEvent(
            signer: signerB,
            kind: 39002,
            createdAt: 100,
            tags: [["d", "pizza"]],
            content: ""
        )
        relayB.setStored([emptyAdminsB, emptyMembersB])

        let group = try SimpleGroup("pizza", [relayA.urlString, relayB.urlString])
        XCTAssertEqual(group.relays(), [relayA.relayUrl, relayB.relayUrl])

        // Queries are lazy until start(): zero relay connections beforehand.
        let metaQueries = group.metadata(fava)
        let adminQueries = group.admins(fava)
        let memberQueries = group.members(fava)
        XCTAssertEqual(metaQueries.map { $0.relay() }, [relayA.relayUrl, relayB.relayUrl])
        XCTAssertEqual(adminQueries.map { $0.relay() }, [relayA.relayUrl, relayB.relayUrl])
        XCTAssertEqual(memberQueries.map { $0.relay() }, [relayA.relayUrl, relayB.relayUrl])
        XCTAssertEqual(relayA.connectCount, 0)
        XCTAssertEqual(relayB.connectCount, 0)

        // Populated one-shot reads on relay A.
        let metaSubA = metaQueries[0].skipCache().closeOnEose().groupable(false).start()
        let adminsSubA = adminQueries[0].skipCache().closeOnEose().groupable(false).start()
        let membersSubA = memberQueries[0].skipCache().closeOnEose().groupable(false).start()

        let metaBackfillA = Observed(metaSubA.backfill())
        let adminsBackfillA = Observed(adminsSubA.backfill())
        let membersBackfillA = Observed(membersSubA.backfill())
        let metaLiveA = Observed(metaSubA.live())
        let adminsLiveA = Observed(adminsSubA.live())
        let membersLiveA = Observed(membersSubA.live())

        await until("relay A one-shot reads complete backfill") {
            metaBackfillA.value == .complete
                && adminsBackfillA.value == .complete
                && membersBackfillA.value == .complete
        }

        let gotMetaA = try XCTUnwrap(metaLiveA.value)
        XCTAssertEqual(gotMetaA.eventId(), metaA.id())
        XCTAssertEqual(gotMetaA.relayPubkey(), signerA.publicKey())
        XCTAssertEqual(gotMetaA.name(), "Relay A Pizza")
        XCTAssertEqual(gotMetaA.about(), "Wood fired")
        XCTAssertTrue(gotMetaA.isPrivate())

        let gotAdminsA = try XCTUnwrap(adminsLiveA.value)
        XCTAssertEqual(gotAdminsA.eventId(), adminsA.id())
        XCTAssertEqual(gotAdminsA.relayPubkey(), signerA.publicKey())
        XCTAssertEqual(gotAdminsA.admins(), [SimpleGroupAdmin(pubkey: alice, roles: ["founder"])])

        let gotMembersA = try XCTUnwrap(membersLiveA.value)
        XCTAssertEqual(gotMembersA.eventId(), membersA.id())
        XCTAssertEqual(gotMembersA.relayPubkey(), signerA.publicKey())
        XCTAssertEqual(gotMembersA.members(), [alice, bob])

        metaSubA.stop()
        adminsSubA.stop()
        membersSubA.stop()

        // Present empty vs confirmed absent one-shot reads on relay B.
        let metaSubB = metaQueries[1].skipCache().closeOnEose().groupable(false).start()
        let adminsSubB = adminQueries[1].skipCache().closeOnEose().groupable(false).start()
        let membersSubB = memberQueries[1].skipCache().closeOnEose().groupable(false).start()

        let metaBackfillB = Observed(metaSubB.backfill())
        let adminsBackfillB = Observed(adminsSubB.backfill())
        let membersBackfillB = Observed(membersSubB.backfill())
        let metaLiveB = Observed(metaSubB.live())
        let adminsLiveB = Observed(adminsSubB.live())
        let membersLiveB = Observed(membersSubB.live())

        await until("relay B one-shot reads complete backfill") {
            metaBackfillB.value == .complete
                && adminsBackfillB.value == .complete
                && membersBackfillB.value == .complete
        }

        XCTAssertNil(metaLiveB.value, "confirmed absent metadata stays nil after EOSE")
        let gotAdminsB = try XCTUnwrap(adminsLiveB.value)
        XCTAssertEqual(gotAdminsB.eventId(), emptyAdminsB.id())
        XCTAssertEqual(gotAdminsB.relayPubkey(), signerB.publicKey())
        XCTAssertTrue(gotAdminsB.admins().isEmpty, "present empty admins decodes as non-nil empty")

        let gotMembersB = try XCTUnwrap(membersLiveB.value)
        XCTAssertEqual(gotMembersB.eventId(), emptyMembersB.id())
        XCTAssertEqual(gotMembersB.relayPubkey(), signerB.publicKey())
        XCTAssertTrue(gotMembersB.members().isEmpty, "present empty members decodes as non-nil empty")

        metaSubB.stop()
        adminsSubB.stop()
        membersSubB.stop()

        // Clearing relay A and re-reading with skipCache() proves stale local cache is bypassed.
        relayA.setStored([])
        let freshAbsentA = group.metadata(fava)[0].skipCache().closeOnEose().groupable(false).start()
        let freshBackfillA = Observed(freshAbsentA.backfill())
        let freshLiveA = Observed(freshAbsentA.live())
        await until("fresh skipCache read on cleared relay A completes") {
            freshBackfillA.value == .complete
        }
        XCTAssertNil(freshLiveA.value)
        freshAbsentA.stop()
    }

    func testClosedRefusalFailsClosedWithReasonAndExplicitStopClearsRequests() async throws {
        let relay = try makeRelay()
        relay.setCloseReason("restricted: members only")
        let fava = try makeFava()
        let group = try SimpleGroup("pizza", [relay.urlString])

        let sub = group.admins(fava)[0].skipCache().closeOnEose().groupable(false).start()
        let live = Observed(sub.live())
        let backfill = Observed(sub.backfill())
        let requests = Observed(sub.requests())
        XCTAssertEqual(requests.value.count, 1)

        let req = requests.value[0]
        XCTAssertEqual(req.relay().url(), relay.relayUrl)
        let progress = Observed(req.progress())

        await until("relay CLOSED refusal reaches ReqProgress") {
            progress.value == ReqProgress(state: .closed("restricted: members only"), eose: false)
        }
        XCTAssertEqual(backfill.value, .pending)
        XCTAssertNil(live.value)

        sub.stop()
        await until("explicit stop clears active requests") {
            requests.value.isEmpty
        }
    }

    func testOngoingLiveUpdatesDisconnectReconnectAndConnectError() async throws {
        let relay = try makeRelay()
        let fava = try makeFava()
        let signer = LocalSigner.generate()
        let alice = LocalSigner.generate().publicKey()
        let bob = LocalSigner.generate().publicKey()
        let carol = LocalSigner.generate().publicKey()

        let v1 = await signTestEvent(
            signer: signer,
            kind: 39002,
            createdAt: 100,
            tags: [["d", "pizza"], ["p", alice.toHex()]],
            content: ""
        )
        relay.setStored([v1])

        let group = try SimpleGroup("pizza", [relay.urlString])
        let sub = group.members(fava)[0].skipCache().groupable(false).start()
        let live = Observed(sub.live())
        let requests = Observed(sub.requests())
        XCTAssertEqual(requests.value.count, 1)

        let req = requests.value[0]
        let connection = Observed(req.relay().connection())
        let connectError = Observed(req.relay().connectError())
        let progress = Observed(req.progress())

        await until("initial live members state reaches EOSE") {
            connection.value == .connected
                && progress.value == ReqProgress(state: .active, eose: true)
                && live.value?.eventId() == v1.id()
        }
        XCTAssertEqual(live.value?.members(), [alice])
        XCTAssertNil(connectError.value)

        // Push a newer live replacement over the open WebSocket.
        let v2 = await signTestEvent(
            signer: signer,
            kind: 39002,
            createdAt: 200,
            tags: [["d", "pizza"], ["p", alice.toHex()], ["p", bob.toHex()]],
            content: ""
        )
        relay.push(v2)
        await until("live update pushes v2") {
            live.value?.eventId() == v2.id()
        }
        XCTAssertEqual(live.value?.members(), [alice, bob])

        // Force-disconnect and hold EOSE on the reconnected REQ so we deterministically observe
        // eose resetting to false while last-known v2 remains intact.
        let v3 = await signTestEvent(
            signer: signer,
            kind: 39002,
            createdAt: 300,
            tags: [["d", "pizza"], ["p", carol.toHex()]],
            content: ""
        )
        relay.setStored([v3])
        relay.setHoldNextEose(true)
        relay.dropClientConnections()

        await until("disconnect resets eose to false while retaining last-known snapshot") {
            !progress.value.eose
        }
        XCTAssertEqual(live.value?.eventId(), v2.id())
        XCTAssertEqual(live.value?.members(), [alice, bob])

        // Reconnect catches up with v3; release EOSE once v3 arrives on the new session.
        await until("reconnect delivers v3 before EOSE") {
            connection.value == .connected && live.value?.eventId() == v3.id()
        }
        XCTAssertFalse(progress.value.eose)
        XCTAssertEqual(live.value?.members(), [carol])

        relay.releaseHeldEose()
        await until("reconnected REQ reaches EOSE again") {
            progress.value == ReqProgress(state: .active, eose: true)
        }

        sub.stop()
        await until("stop tears down ongoing live request") {
            requests.value.isEmpty
        }

        // Unreachable loopback port surfaces connectError() and retrying state, fail-closed.
        let refusedPort = try allocateRefusedLoopbackPort()
        let unreachableGroup = try SimpleGroup("pizza", ["ws://127.0.0.1:\(refusedPort)"])
        let unreachableSub = unreachableGroup.metadata(fava)[0]
            .skipCache()
            .closeOnEose()
            .groupable(false)
            .start()
        let unreachableReqs = Observed(unreachableSub.requests())
        let unreachableBackfill = Observed(unreachableSub.backfill())
        let unreachableReq = try XCTUnwrap(unreachableReqs.value.first)
        let unreachableConn = Observed(unreachableReq.relay().connection())
        let unreachableErr = Observed(unreachableReq.relay().connectError())

        await until("unreachable relay records connectError and enters retrying") {
            unreachableErr.value != nil && unreachableConn.value == .retrying
        }
        XCTAssertFalse(try XCTUnwrap(unreachableErr.value).description().isEmpty)
        XCTAssertEqual(unreachableBackfill.value, .pending)
        unreachableSub.stop()
    }
}
