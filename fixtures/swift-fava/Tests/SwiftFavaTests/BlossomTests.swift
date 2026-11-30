import Darwin
import Fava
import Foundation
import XCTest

// MARK: - Local Loopback HTTP Test Server

private struct CapturedHttpRequest: Sendable {
    let method: String
    let path: String
    let query: String?
    let headers: [String: String]
    let body: Data

    func header(_ name: String) -> String? {
        headers[name.lowercased()]
    }

    func decodeNostrAuth() throws -> [String: Any] {
        guard let auth = header("authorization"), auth.hasPrefix("Nostr ") else {
            throw NSError(domain: "TestBlossomServer", code: 1, userInfo: [
                NSLocalizedDescriptionKey: "missing Nostr Authorization header"
            ])
        }
        let b64 = String(auth.dropFirst("Nostr ".count))
        guard let jsonData = Data(base64Encoded: b64),
              let object = try JSONSerialization.jsonObject(with: jsonData) as? [String: Any]
        else {
            throw NSError(domain: "TestBlossomServer", code: 2, userInfo: [
                NSLocalizedDescriptionKey: "invalid base64/JSON in Authorization header"
            ])
        }
        return object
    }
}

private enum TestHttpAction: Sendable {
    case simple(status: Int, headers: [(String, String)] = [], body: Data = Data())
    case chunked(status: Int, headers: [(String, String)] = [], chunks: [Data], delayMs: UInt32 = 15)
    case dropMidStream(contentLength: Int, firstChunk: Data)
    case stallAfterFirstChunk(contentLength: Int, firstChunk: Data, maxStallSeconds: TimeInterval)
}

private final class Locked<Value>: @unchecked Sendable {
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

/// Minimal loopback HTTP/1.1 server over POSIX sockets for deterministic offline Blossom tests.
private final class TestBlossomServer: @unchecked Sendable {
    typealias Handler = @Sendable (CapturedHttpRequest, Int) -> TestHttpAction

    let port: UInt16
    let baseURL: String

    private let listenFd: Int32
    private let stopped = Locked(false)
    private let state = Locked<[CapturedHttpRequest]>([])
    private let activeClients = Locked<Set<Int32>>([])
    private let handler: Handler
    private let acceptQueue = DispatchQueue(label: "test.blossom.server.accept")
    private let clientQueue = DispatchQueue(label: "test.blossom.server.clients", attributes: .concurrent)

    init(handler: @escaping Handler) throws {
        self.handler = handler

        let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else {
            throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
        }
        var yes: Int32 = 1
        Darwin.setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
        Darwin.setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &yes, socklen_t(MemoryLayout<Int32>.size))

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
        guard bindResult == 0 else {
            let err = errno
            Darwin.close(fd)
            throw POSIXError(POSIXErrorCode(rawValue: err) ?? .EADDRINUSE)
        }

        guard Darwin.listen(fd, 32) == 0 else {
            let err = errno
            Darwin.close(fd)
            throw POSIXError(POSIXErrorCode(rawValue: err) ?? .EIO)
        }

        var boundAddr = sockaddr_in()
        var boundLen = socklen_t(MemoryLayout<sockaddr_in>.size)
        let nameResult = withUnsafeMutablePointer(to: &boundAddr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                Darwin.getsockname(fd, sockPtr, &boundLen)
            }
        }
        guard nameResult == 0 else {
            let err = errno
            Darwin.close(fd)
            throw POSIXError(POSIXErrorCode(rawValue: err) ?? .EIO)
        }

        self.listenFd = fd
        self.port = UInt16(bigEndian: boundAddr.sin_port)
        self.baseURL = "http://127.0.0.1:\(self.port)"

        acceptQueue.async { [weak self] in
            self?.acceptLoop()
        }
    }

    var serverUrl: ServerUrl {
        try! ServerUrl.parse(baseURL)
    }

    var requests: [CapturedHttpRequest] {
        state.withLock { $0 }
    }

    func stop() {
        let alreadyStopped = stopped.withLock { flag -> Bool in
            let prev = flag
            flag = true
            return prev
        }
        if alreadyStopped { return }
        Darwin.shutdown(listenFd, SHUT_RDWR)
        Darwin.close(listenFd)
        let clients = activeClients.withLock { set -> [Int32] in
            let list = Array(set)
            set.removeAll()
            return list
        }
        for clientFd in clients {
            Darwin.shutdown(clientFd, SHUT_RDWR)
        }
    }

    deinit {
        stop()
    }

    private func acceptLoop() {
        while !stopped.withLock({ $0 }) {
            var clientAddr = sockaddr_in()
            var clientLen = socklen_t(MemoryLayout<sockaddr_in>.size)
            let clientFd = withUnsafeMutablePointer(to: &clientAddr) { ptr in
                ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                    Darwin.accept(listenFd, sockPtr, &clientLen)
                }
            }
            if clientFd < 0 {
                if errno == EINTR { continue }
                break
            }
            var yes: Int32 = 1
            Darwin.setsockopt(clientFd, SOL_SOCKET, SO_NOSIGPIPE, &yes, socklen_t(MemoryLayout<Int32>.size))
            activeClients.withLock { $0.insert(clientFd) }
            clientQueue.async { [weak self] in
                self?.handleClient(clientFd)
            }
        }
    }

    private func handleClient(_ fd: Int32) {
        defer {
            activeClients.withLock { $0.remove(fd) }
            Darwin.close(fd)
        }
        guard let request = readRequest(fd) else { return }
        let index = state.withLock { list -> Int in
            let idx = list.count
            list.append(request)
            return idx
        }
        let action = handler(request, index)
        writeAction(fd, action)
    }

    private func readRequest(_ fd: Int32) -> CapturedHttpRequest? {
        var buffer = Data()
        var chunk = [UInt8](repeating: 0, count: 16384)
        let separator = Data("\r\n\r\n".utf8)
        var headerEnd: Range<Data.Index>?

        while headerEnd == nil {
            let n = Darwin.recv(fd, &chunk, chunk.count, 0)
            if n <= 0 { return nil }
            buffer.append(contentsOf: chunk[0..<n])
            headerEnd = buffer.range(of: separator)
        }

        guard let headerRange = headerEnd else { return nil }
        let headerData = buffer[..<headerRange.lowerBound]
        guard let headerText = String(data: headerData, encoding: .utf8) else { return nil }
        let lines = headerText.components(separatedBy: "\r\n")
        guard let requestLine = lines.first else { return nil }
        let parts = requestLine.split(separator: " ", maxSplits: 2)
        guard parts.count >= 2 else { return nil }
        let method = String(parts[0])
        let rawTarget = String(parts[1])
        let path: String
        let query: String?
        if let qIdx = rawTarget.firstIndex(of: "?") {
            path = String(rawTarget[..<qIdx])
            query = String(rawTarget[rawTarget.index(after: qIdx)...])
        } else {
            path = rawTarget
            query = nil
        }

        var headers: [String: String] = [:]
        for line in lines.dropFirst() {
            if let colon = line.firstIndex(of: ":") {
                let key = line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()
                let value = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
                headers[key] = value
            }
        }

        var body = Data(buffer[headerRange.upperBound...])
        if let lengthStr = headers["content-length"], let expected = Int(lengthStr) {
            while body.count < expected {
                let n = Darwin.recv(fd, &chunk, min(chunk.count, expected - body.count), 0)
                if n <= 0 { break }
                body.append(contentsOf: chunk[0..<n])
            }
        }

        return CapturedHttpRequest(
            method: method,
            path: path,
            query: query,
            headers: headers,
            body: body
        )
    }

    private func writeAll(_ fd: Int32, _ data: Data) -> Bool {
        data.withUnsafeBytes { rawBuffer in
            guard let base = rawBuffer.baseAddress else { return true }
            var sent = 0
            while sent < rawBuffer.count {
                let n = Darwin.send(fd, base.advanced(by: sent), rawBuffer.count - sent, 0)
                if n <= 0 { return false }
                sent += n
            }
            return true
        }
    }

    private func statusText(_ code: Int) -> String {
        switch code {
        case 200: "OK"
        case 204: "No Content"
        case 401: "Unauthorized"
        case 403: "Forbidden"
        case 404: "Not Found"
        case 413: "Payload Too Large"
        default: "Status"
        }
    }

    private func writeAction(_ fd: Int32, _ action: TestHttpAction) {
        switch action {
        case let .simple(status, headers, body):
            var head = "HTTP/1.1 \(status) \(statusText(status))\r\n"
            head += "Content-Length: \(body.count)\r\n"
            head += "Connection: close\r\n"
            for (k, v) in headers {
                head += "\(k): \(v)\r\n"
            }
            head += "\r\n"
            _ = writeAll(fd, Data(head.utf8))
            if !body.isEmpty {
                _ = writeAll(fd, body)
            }

        case let .chunked(status, headers, chunks, delayMs):
            let total = chunks.reduce(0) { $0 + $1.count }
            var head = "HTTP/1.1 \(status) \(statusText(status))\r\n"
            head += "Content-Length: \(total)\r\n"
            head += "Connection: close\r\n"
            for (k, v) in headers {
                head += "\(k): \(v)\r\n"
            }
            head += "\r\n"
            guard writeAll(fd, Data(head.utf8)) else { return }
            for chunk in chunks {
                guard writeAll(fd, chunk) else { return }
                if delayMs > 0 {
                    usleep(delayMs * 1000)
                }
            }

        case let .dropMidStream(contentLength, firstChunk):
            var head = "HTTP/1.1 200 OK\r\n"
            head += "Content-Length: \(contentLength)\r\n"
            head += "Connection: close\r\n\r\n"
            _ = writeAll(fd, Data(head.utf8))
            _ = writeAll(fd, firstChunk)
            // Abruptly close socket without sending the remaining bytes.

        case let .stallAfterFirstChunk(contentLength, firstChunk, maxStallSeconds):
            var head = "HTTP/1.1 200 OK\r\n"
            head += "Content-Length: \(contentLength)\r\n"
            head += "Connection: close\r\n\r\n"
            guard writeAll(fd, Data(head.utf8)) else { return }
            guard writeAll(fd, firstChunk) else { return }
            let deadline = Date().addingTimeInterval(maxStallSeconds)
            var pfd = pollfd(fd: fd, events: Int16(POLLIN | POLLHUP), revents: 0)
            while Date() < deadline && !stopped.withLock({ $0 }) {
                let res = Darwin.poll(&pfd, 1, 50)
                if res > 0 {
                    var byte: UInt8 = 0
                    let n = Darwin.recv(fd, &byte, 1, MSG_PEEK)
                    if n <= 0 { break }
                }
            }
        }
    }
}

// MARK: - Helpers

private func descriptorJSON(
    url: String,
    sha256: String,
    size: Int,
    mimeType: String? = "application/octet-stream",
    uploaded: UInt64 = 1_700_000_000
) -> Data {
    var dict: [String: Any] = [
        "url": url,
        "sha256": sha256,
        "size": size,
        "uploaded": uploaded,
    ]
    if let mimeType {
        dict["type"] = mimeType
    }
    return try! JSONSerialization.data(withJSONObject: dict)
}

private func deterministicBytes(count: Int, seed: UInt8 = 0x5A) -> Data {
    var bytes = [UInt8](repeating: 0, count: count)
    for i in 0..<count {
        bytes[i] = UInt8((i &* 31 &+ Int(seed)) & 0xFF)
    }
    return Data(bytes)
}

private func findTag(_ event: [String: Any], name: String) -> String? {
    guard let tags = event["tags"] as? [[String]] else { return nil }
    return tags.first(where: { $0.first == name && $0.count >= 2 })?[1]
}

// MARK: - Blossom Swift E2E Tests

@MainActor
final class BlossomTests: XCTestCase {
    private var directories: [URL] = []
    private var servers: [TestBlossomServer] = []

    override func tearDown() async throws {
        for server in servers { server.stop() }
        servers.removeAll()
        for directory in directories { try? FileManager.default.removeItem(at: directory) }
        directories.removeAll()
    }

    private func makeLocalFava(loggedIn signer: LocalSigner? = nil) throws -> Fava {
        let directory = try makeDirectory()
        directories.append(directory)
        let fava = try appFava(in: directory, routers: [])
        if let signer {
            fava.logIn(Session.signer(signer: signer.signer()))
        }
        return fava
    }

    private func startServer(_ handler: @escaping TestBlossomServer.Handler) throws -> TestBlossomServer {
        let server = try TestBlossomServer(handler: handler)
        servers.append(server)
        return server
    }

    // 1. ServerList editing, toEventBuilder, reactive blossomServers(for:), and value types
    func testServerListEditingAndReactiveBlossomServers() async throws {
        let primary = try ServerUrl.parse("https://blossom.example.com")
        let primarySlash = try ServerUrl.parse("https://blossom.example.com/")
        let backup = try ServerUrl.parse("https://cdn.example.net/")
        XCTAssertEqual(primary, primarySlash)
        XCTAssertEqual(primary.asStr(), "https://blossom.example.com")
        XCTAssertEqual(primarySlash.asStr(), "https://blossom.example.com/")
        XCTAssertThrowsError(try ServerUrl.parse("ftp://invalid.example"))

        let list = ServerList()
            .addServer(primary)
            .addServer(backup)
            .addServer(primarySlash)
        XCTAssertEqual(list.servers(), [primary, backup])

        let removed = list.removeServer(primarySlash)
        XCTAssertEqual(removed.servers(), [backup])

        let payload = Data("hello blossom".utf8)
        let hash = BlobHash.sha256(payload)
        XCTAssertEqual(try BlobHash.fromHex(hash.toHex()), hash)
        let parsedUrl = try BlossomUrl.parse("https://blossom.example.com/\(hash.toHex()).png")
        XCTAssertEqual(parsedUrl.server(), primary)
        XCTAssertEqual(parsedUrl.sha256(), hash)
        XCTAssertEqual(parsedUrl.extension(), "png")
        XCTAssertEqual(BlossomUrl(primary, hash, "png"), parsedUrl)

        // Reactive observation over Fava when publishing kind 10063 via the single publishing door
        let signer = LocalSigner.generate()
        let fava = try makeLocalFava(loggedIn: signer)
        let liveServers = Observed(fava.blossomServers(for: signer.publicKey()))
        XCTAssertNil(liveServers.value)

        _ = try fava.publish(.builder(list.toEventBuilder())).start()
        await until("blossomServers receives the published kind 10063 list") {
            liveServers.value?.servers() == [primary, backup]
        }

        // Edit and republish an updated list and verify reactive update
        let updated = try XCTUnwrap(liveServers.value).removeServer(primary)
        _ = try fava.publish(.builder(updated.toEventBuilder())).start()
        await until("blossomServers reflects the updated kind 10063 list") {
            liveServers.value?.servers() == [backup]
        }
    }

    // 2. Upload with Data and with a temp file on disk, checking auth, headers, progress, and errors
    func testUploadDataAndFileWithProgressAndAuth() async throws {
        let signer = LocalSigner.generate()
        let fava = try makeLocalFava(loggedIn: signer)

        let payload = deterministicBytes(count: 196_608, seed: 0x33) // 192 KiB (3 x 64 KiB chunks)
        let expectedHash = BlobHash.sha256(payload)
        let serverBox = Locked<String>("")

        let server = try startServer { req, _ in
            guard req.method == "PUT", req.path == "/upload" else {
                return .simple(status: 404)
            }
            if req.header("content-type") == "application/x-reject" {
                return .simple(
                    status: 413,
                    headers: [("X-Reason", "blob exceeds limit")]
                )
            }
            let base = serverBox.withLock { $0 }
            let hash = BlobHash.sha256(req.body).toHex()
            let json = descriptorJSON(
                url: "\(base)/\(hash)",
                sha256: hash,
                size: req.body.count,
                mimeType: req.header("content-type"),
                uploaded: 1_712_345_678
            )
            return .simple(
                status: 200,
                headers: [("Content-Type", "application/json")],
                body: json
            )
        }
        serverBox.withLock { $0 = server.baseURL }

        // Upload from Data
        let dataProgress = Locked<[TransferProgress]>([])
        let desc1 = try await fava.blossomUpload(
            to: server.serverUrl,
            data: payload,
            contentType: "image/png",
            onProgress: { p in dataProgress.withLock { $0.append(p) } }
        )
        XCTAssertEqual(desc1.sha256, expectedHash)
        XCTAssertEqual(desc1.size, UInt64(payload.count))
        XCTAssertEqual(desc1.mimeType, "image/png")
        XCTAssertEqual(desc1.uploaded, 1_712_345_678)
        XCTAssertEqual(desc1.url, "\(server.baseURL)/\(expectedHash.toHex())")

        let dataUpdates = dataProgress.withLock { $0 }
        XCTAssertGreaterThanOrEqual(dataUpdates.count, 3)
        XCTAssertEqual(dataUpdates.last?.transferred, UInt64(payload.count))
        XCTAssertEqual(dataUpdates.last?.total, UInt64(payload.count))

        // Verify BUD-02 Authorization header on the captured upload request
        let firstReq = try XCTUnwrap(server.requests.first)
        XCTAssertEqual(firstReq.body, payload)
        XCTAssertEqual(firstReq.header("x-sha-256"), expectedHash.toHex())
        let authEvent = try firstReq.decodeNostrAuth()
        XCTAssertEqual(authEvent["kind"] as? Int, 24242)
        XCTAssertEqual(authEvent["pubkey"] as? String, signer.publicKey().toHex())
        XCTAssertEqual(findTag(authEvent, name: "t"), "upload")
        XCTAssertEqual(findTag(authEvent, name: "x"), expectedHash.toHex())
        XCTAssertNotNil(findTag(authEvent, name: "expiration"))

        // Upload from a temp file on disk (streaming without buffering in RAM)
        let tempDir = try makeDirectory()
        directories.append(tempDir)
        let fileURL = tempDir.appendingPathComponent("sample.bin")
        let filePayload = deterministicBytes(count: 200_000, seed: 0x7F)
        let fileHash = BlobHash.sha256(filePayload)
        try filePayload.write(to: fileURL)

        let fileProgress = Locked<[TransferProgress]>([])
        let desc2 = try await fava.blossomUpload(
            to: server.serverUrl,
            fileURL: fileURL,
            contentType: "application/octet-stream",
            onProgress: { p in fileProgress.withLock { $0.append(p) } }
        )
        XCTAssertEqual(desc2.sha256, fileHash)
        XCTAssertEqual(desc2.size, UInt64(filePayload.count))
        let fileUpdates = fileProgress.withLock { $0 }
        XCTAssertGreaterThanOrEqual(fileUpdates.count, 3)
        XCTAssertEqual(fileUpdates.last?.transferred, UInt64(filePayload.count))
        XCTAssertEqual(fileUpdates.last?.total, UInt64(filePayload.count))

        // Verify server error surfaces X-Reason
        do {
            _ = try await fava.blossomUpload(
                to: server.serverUrl,
                data: Data("tiny".utf8),
                contentType: "application/x-reject"
            )
            XCTFail("expected BlossomError.Server")
        } catch let BlossomError.Server(message) {
            XCTAssertTrue(message.contains("413"), message)
            XCTAssertTrue(message.contains("blob exceeds limit"), message)
        }
    }

    // 3. Streaming download, incremental chunks, progress callbacks, extension, and 401 auth retry
    func testDownloadStreamIncrementalAndAuthRetry() async throws {
        let signer = LocalSigner.generate()
        let fava = try makeLocalFava(loggedIn: signer)

        let chunk1 = deterministicBytes(count: 40_000, seed: 1)
        let chunk2 = deterministicBytes(count: 40_000, seed: 2)
        let chunk3 = deterministicBytes(count: 40_000, seed: 3)
        let fullPayload = chunk1 + chunk2 + chunk3
        let hash = BlobHash.sha256(fullPayload)

        let server = try startServer { req, attempt in
            if req.path == "/\(hash.toHex()).png" {
                if attempt == 0 {
                    return .simple(status: 401, headers: [("X-Reason", "auth required")])
                }
                return .chunked(
                    status: 200,
                    headers: [("Content-Type", "image/png")],
                    chunks: [chunk1, chunk2, chunk3],
                    delayMs: 20
                )
            }
            return .simple(status: 404)
        }

        let progress = Locked<[TransferProgress]>([])
        let url = BlossomUrl(server.serverUrl, hash, "png")
        var received = Data()
        var chunkCount = 0
        var resetCount = 0

        for try await item in fava.blossomDownloadStream(
            url: url,
            onProgress: { p in progress.withLock { $0.append(p) } }
        ) {
            switch item {
            case let .data(bytes):
                chunkCount += 1
                received.append(bytes)
            case .reset:
                resetCount += 1
                received.removeAll()
            }
        }

        XCTAssertEqual(received, fullPayload)
        XCTAssertGreaterThanOrEqual(chunkCount, 2, "chunks should stream incrementally")
        XCTAssertEqual(resetCount, 0)

        let updates = progress.withLock { $0 }
        XCTAssertFalse(updates.isEmpty)
        XCTAssertEqual(updates.last?.transferred, UInt64(fullPayload.count))
        XCTAssertEqual(updates.last?.total, UInt64(fullPayload.count))

        // Verify 401 triggered a single kind 24242 `get` auth retry
        XCTAssertEqual(server.requests.count, 2)
        XCTAssertNil(server.requests[0].header("authorization"))
        let retryAuth = try server.requests[1].decodeNostrAuth()
        XCTAssertEqual(retryAuth["kind"] as? Int, 24242)
        XCTAssertEqual(findTag(retryAuth, name: "t"), "get")
        XCTAssertEqual(findTag(retryAuth, name: "x"), hash.toHex())

        // Also exercise collected blossomDownload(sha256:servers:extension:)
        let collected = try await fava.blossomDownload(
            sha256: hash,
            servers: [server.serverUrl],
            extension: "png"
        )
        XCTAssertEqual(collected, fullPayload)
    }

    // 4. Automatic fallback across servers: 404 fallback, mid-stream corruption + .reset,
    //    mid-stream TCP drop + .reset, and lazy author kind 10063 fallback
    func testDownloadFallback404CorruptionDropAndAuthor10063() async throws {
        let signer = LocalSigner.generate()
        let fava = try makeLocalFava(loggedIn: signer)

        let payload = deterministicBytes(count: 65_536, seed: 0x42)
        let hash = BlobHash.sha256(payload)
        let corruptPayload = deterministicBytes(count: 65_536, seed: 0x99)

        let server404 = try startServer { _, _ in
            .simple(status: 404, headers: [("X-Reason", "missing")])
        }
        let serverCorrupt = try startServer { _, _ in
            .simple(status: 200, body: corruptPayload)
        }
        let serverDrop = try startServer { _, _ in
            .dropMidStream(contentLength: payload.count, firstChunk: Data(payload.prefix(4096)))
        }
        let serverGood = try startServer { req, _ in
            if req.path == "/\(hash.toHex())" {
                return .simple(status: 200, body: payload)
            }
            return .simple(status: 404)
        }

        // Case A: 404 on server 1 -> silent fallback to server 2 (no .reset emitted)
        var resetsA: [ServerUrl] = []
        var bytesA = Data()
        for try await chunk in fava.blossomDownloadStream(
            sha256: hash,
            servers: [server404.serverUrl, serverGood.serverUrl]
        ) {
            switch chunk {
            case let .data(data): bytesA.append(data)
            case let .reset(server):
                resetsA.append(server)
                bytesA.removeAll()
            }
        }
        XCTAssertEqual(bytesA, payload)
        XCTAssertTrue(resetsA.isEmpty)

        // Case B: Corrupt body on server 1 -> emits .reset(server: serverGood) -> succeeds
        var resetsB: [ServerUrl] = []
        var bytesB = Data()
        let progressB = Locked<[TransferProgress]>([])
        for try await chunk in fava.blossomDownloadStream(
            sha256: hash,
            servers: [serverCorrupt.serverUrl, serverGood.serverUrl],
            onProgress: { p in progressB.withLock { $0.append(p) } }
        ) {
            switch chunk {
            case let .data(data): bytesB.append(data)
            case let .reset(server):
                resetsB.append(server)
                bytesB.removeAll()
            }
        }
        XCTAssertEqual(bytesB, payload)
        XCTAssertEqual(resetsB, [serverGood.serverUrl])
        XCTAssertTrue(progressB.withLock { $0.contains(where: { $0.transferred == 0 }) })

        // Case C: Mid-stream socket drop on server 1 -> emits .reset(server: serverGood) -> succeeds
        var resetsC: [ServerUrl] = []
        var bytesC = Data()
        for try await chunk in fava.blossomDownloadStream(
            sha256: hash,
            servers: [serverDrop.serverUrl, serverGood.serverUrl]
        ) {
            switch chunk {
            case let .data(data): bytesC.append(data)
            case let .reset(server):
                resetsC.append(server)
                bytesC.removeAll()
            }
        }
        XCTAssertEqual(bytesC, payload)
        XCTAssertEqual(resetsC, [serverGood.serverUrl])

        // Case D: Lazy author kind 10063 fallback when explicit server fails
        let list = ServerList().addServer(serverGood.serverUrl)
        _ = try fava.publish(.builder(list.toEventBuilder())).start()
        let liveServers = Observed(fava.blossomServers(for: signer.publicKey()))
        await until("kind 10063 is cached") { liveServers.value?.servers() == [serverGood.serverUrl] }

        let viaAuthor = try await fava.blossomDownload(
            sha256: hash,
            servers: [server404.serverUrl],
            author: signer.publicKey()
        )
        XCTAssertEqual(viaAuthor, payload)

        // Case E: All servers corrupt -> never terminates cleanly, throws AllServersFailed
        do {
            _ = try await fava.blossomDownload(
                sha256: hash,
                servers: [serverCorrupt.serverUrl]
            )
            XCTFail("expected BlossomError.AllServersFailed")
        } catch let BlossomError.AllServersFailed(message) {
            XCTAssertTrue(message.contains("SHA-256 mismatch"), message)
        }
    }

    // 5. blossomList (with since/until and 401 auth retry) and blossomDelete (kind 24242 auth)
    func testListWithAuthRetryAndDelete() async throws {
        let signer = LocalSigner.generate()
        let fava = try makeLocalFava(loggedIn: signer)
        let hash = BlobHash.sha256(Data("delete me".utf8))
        let serverBox = Locked<String>("")

        let server = try startServer { req, _ in
            if req.method == "GET", req.path == "/list/\(signer.publicKey().toHex())" {
                if req.header("authorization") == nil {
                    return .simple(status: 401, headers: [("X-Reason", "list requires auth")])
                }
                let base = serverBox.withLock { $0 }
                let entry: [String: Any] = [
                    "url": "\(base)/\(hash.toHex())",
                    "sha256": hash.toHex(),
                    "size": 9,
                    "type": "text/plain",
                    "uploaded": 150,
                ]
                let body = try! JSONSerialization.data(withJSONObject: [entry])
                return .simple(
                    status: 200,
                    headers: [("Content-Type", "application/json")],
                    body: body
                )
            }
            if req.method == "DELETE", req.path == "/\(hash.toHex())" {
                return .simple(status: 204)
            }
            return .simple(status: 404)
        }
        serverBox.withLock { $0 = server.baseURL }

        let listed = try await fava.blossomList(
            on: server.serverUrl,
            pubkey: signer.publicKey(),
            since: 100,
            until: 200
        )
        XCTAssertEqual(listed.count, 1)
        XCTAssertEqual(listed[0].sha256, hash)
        XCTAssertEqual(listed[0].size, 9)
        XCTAssertEqual(listed[0].mimeType, "text/plain")
        XCTAssertEqual(listed[0].uploaded, 150)

        XCTAssertEqual(server.requests.count, 2)
        XCTAssertEqual(server.requests[0].query, "since=100&until=200")
        XCTAssertNil(server.requests[0].header("authorization"))
        let listAuth = try server.requests[1].decodeNostrAuth()
        XCTAssertEqual(listAuth["kind"] as? Int, 24242)
        XCTAssertEqual(listAuth["pubkey"] as? String, signer.publicKey().toHex())
        XCTAssertEqual(findTag(listAuth, name: "t"), "list")
        XCTAssertNotNil(findTag(listAuth, name: "expiration"))

        try await fava.blossomDelete(on: server.serverUrl, sha256: hash)
        XCTAssertEqual(server.requests.count, 3)
        let deleteReq = server.requests[2]
        XCTAssertEqual(deleteReq.method, "DELETE")
        XCTAssertEqual(deleteReq.path, "/\(hash.toHex())")
        let deleteAuth = try deleteReq.decodeNostrAuth()
        XCTAssertEqual(deleteAuth["kind"] as? Int, 24242)
        XCTAssertEqual(deleteAuth["pubkey"] as? String, signer.publicKey().toHex())
        XCTAssertEqual(findTag(deleteAuth, name: "t"), "delete")
        XCTAssertEqual(findTag(deleteAuth, name: "x"), hash.toHex())
        XCTAssertNotNil(findTag(deleteAuth, name: "expiration"))
    }

    // 6. Swift Task.cancel() mid-transfer prompts immediate cancellation in Rust
    func testSwiftTaskCancellationMidTransferCancelsPromptly() async throws {
        let fava = try makeLocalFava()
        let hash = BlobHash.sha256(Data("never finishes".utf8))
        let firstChunk = deterministicBytes(count: 8192, seed: 0xAA)

        let server = try startServer { _, _ in
            .stallAfterFirstChunk(
                contentLength: 10_000_000,
                firstChunk: firstChunk,
                maxStallSeconds: 30
            )
        }

        // Cancel a streaming download mid-flight
        let streamFirstChunkArrived = XCTestExpectation(description: "first chunk arrived")
        let streamTask = Task { () throws -> Void in
            for try await chunk in fava.blossomDownloadStream(
                sha256: hash,
                servers: [server.serverUrl]
            ) {
                if case .data = chunk {
                    streamFirstChunkArrived.fulfill()
                }
            }
        }

        await fulfillment(of: [streamFirstChunkArrived], timeout: 5)
        let cancelStart = ContinuousClock.now
        streamTask.cancel()
        do {
            try await streamTask.value
            XCTFail("expected cancellation error")
        } catch BlossomError.Cancelled {
            // Expected Rust cancellation propagated via TransferCancel
        } catch is CancellationError {
            // Also acceptable if Swift cancelled between chunks
        }
        let streamElapsed = ContinuousClock.now - cancelStart
        XCTAssertLessThan(streamElapsed, .seconds(2), "stream cancellation should finish promptly")

        // Cancel a collected download mid-flight
        let bytesFirstProgressArrived = XCTestExpectation(description: "first progress arrived")
        let fulfilled = Locked(false)
        let bytesTask = Task { () throws -> Data in
            try await fava.blossomDownload(
                sha256: hash,
                servers: [server.serverUrl],
                onProgress: { _ in
                    let shouldFulfill = fulfilled.withLock { done -> Bool in
                        if done { return false }
                        done = true
                        return true
                    }
                    if shouldFulfill {
                        bytesFirstProgressArrived.fulfill()
                    }
                }
            )
        }

        await fulfillment(of: [bytesFirstProgressArrived], timeout: 5)
        let bytesCancelStart = ContinuousClock.now
        bytesTask.cancel()
        do {
            _ = try await bytesTask.value
            XCTFail("expected cancellation error")
        } catch BlossomError.Cancelled {
            // Expected
        } catch is CancellationError {
            // Also acceptable
        }
        let bytesElapsed = ContinuousClock.now - bytesCancelStart
        XCTAssertLessThan(bytesElapsed, .seconds(2), "download cancellation should finish promptly")
    }
}
