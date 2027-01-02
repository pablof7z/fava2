import FavaGenerated
import Foundation

extension LiveServerList: LiveSource {}

private final class ClosureProgressListener: ProgressListener, Sendable {
    private let callback: @Sendable (TransferProgress) -> Void

    init(_ callback: @escaping @Sendable (TransferProgress) -> Void) {
        self.callback = callback
    }

    func onProgress(_ progress: TransferProgress) {
        callback(progress)
    }
}

/// Pulls verified chunks lazily from Rust on demand so backpressure is preserved and task
/// cancellation or early stream exit cancels Rust's `CancellationToken` immediately.
private actor DownloadPuller {
    private let fava: Fava
    private let target: DownloadTarget
    private let servers: [ServerUrl]
    private let author: PublicKey?
    private let fileExtension: String?
    private let signer: AnySigner?
    private let listener: ClosureProgressListener?
    private let cancel: TransferCancel
    private var stream: BlossomDownloadStream?
    private var finished = false

    init(
        fava: Fava,
        target: DownloadTarget,
        servers: [ServerUrl],
        author: PublicKey?,
        fileExtension: String?,
        signer: AnySigner?,
        listener: ClosureProgressListener?,
        cancel: TransferCancel
    ) {
        self.fava = fava
        self.target = target
        self.servers = servers
        self.author = author
        self.fileExtension = fileExtension
        self.signer = signer
        self.listener = listener
        self.cancel = cancel
    }

    deinit {
        cancel.cancel()
    }

    func next() async throws -> BlossomDownloadChunk? {
        if finished {
            return nil
        }
        let active: BlossomDownloadStream
        if let existing = stream {
            active = existing
        } else {
            do {
                let opened = try await withTaskCancellationHandler {
                    try await packageBlossomDownloadStream(
                        self.fava,
                        self.target,
                        self.servers,
                        self.author,
                        self.fileExtension,
                        self.signer,
                        self.listener,
                        self.cancel
                    )
                } onCancel: {
                    self.cancel.cancel()
                }
                stream = opened
                active = opened
            } catch {
                finished = true
                throw error
            }
        }
        do {
            let chunk = try await withTaskCancellationHandler {
                try await active.nextChunk()
            } onCancel: {
                self.cancel.cancel()
            }
            if chunk == nil {
                finished = true
            }
            return chunk
        } catch {
            finished = true
            throw error
        }
    }
}

extension Fava {
    /// The newest kind 10063 Blossom media server list of `author`, `nil` until one is known.
    /// Holding the result keeps the subscription open; `@Live` holds it per view.
    public func blossomServers(for author: PublicKey) -> LiveServerList {
        packageBlossomServers(self, author)
    }

    /// Uploads in-memory bytes to one Blossom server (`PUT /upload`).
    public func blossomUpload(
        to server: ServerUrl,
        data: Data,
        contentType: String? = nil,
        signer: AnySigner? = nil,
        onProgress: (@Sendable (TransferProgress) -> Void)? = nil
    ) async throws -> BlobDescriptor {
        try await uploadBlossomBytes(
            to: server, data: data, contentType: contentType,
            session: signer.map { Session.signer(signer: $0) }, onProgress: onProgress
        )
    }

    /// Uploads bytes using the account captured for a multi-step operation.
    public func blossomUpload(
        to server: ServerUrl,
        data: Data,
        contentType: String? = nil,
        as session: Session,
        onProgress: (@Sendable (TransferProgress) -> Void)? = nil
    ) async throws -> BlobDescriptor {
        try await uploadBlossomBytes(
            to: server, data: data, contentType: contentType, session: session, onProgress: onProgress
        )
    }

    private func uploadBlossomBytes(
        to server: ServerUrl,
        data: Data,
        contentType: String?,
        session: Session?,
        onProgress: (@Sendable (TransferProgress) -> Void)?
    ) async throws -> BlobDescriptor {
        let cancel = TransferCancel()
        let listener = onProgress.map(ClosureProgressListener.init)
        return try await withTaskCancellationHandler {
            try await packageBlossomUploadBytes(
                self, server, data, contentType, session, listener, cancel
            )
        } onCancel: {
            cancel.cancel()
        }
    }

    /// Streams a file from disk to one Blossom server (`PUT /upload`) without buffering it in RAM.
    public func blossomUpload(
        to server: ServerUrl,
        filePath: String,
        contentType: String? = nil,
        signer: AnySigner? = nil,
        onProgress: (@Sendable (TransferProgress) -> Void)? = nil
    ) async throws -> BlobDescriptor {
        let cancel = TransferCancel()
        let listener = onProgress.map(ClosureProgressListener.init)
        return try await withTaskCancellationHandler {
            try await packageBlossomUploadFile(
                self,
                server,
                filePath,
                contentType,
                signer,
                listener,
                cancel
            )
        } onCancel: {
            cancel.cancel()
        }
    }

    /// Streams a file URL from disk to one Blossom server (`PUT /upload`) without buffering it in
    /// RAM.
    public func blossomUpload(
        to server: ServerUrl,
        fileURL: URL,
        contentType: String? = nil,
        signer: AnySigner? = nil,
        onProgress: (@Sendable (TransferProgress) -> Void)? = nil
    ) async throws -> BlobDescriptor {
        try await blossomUpload(
            to: server,
            filePath: fileURL.path,
            contentType: contentType,
            signer: signer,
            onProgress: onProgress
        )
    }

    /// Downloads a SHA-256-verified blob by hash with automatic server fallback.
    public func blossomDownload(
        sha256: BlobHash,
        servers: [ServerUrl] = [],
        author: PublicKey? = nil,
        extension fileExtension: String? = nil,
        signer: AnySigner? = nil,
        onProgress: (@Sendable (TransferProgress) -> Void)? = nil
    ) async throws -> Data {
        try await downloadBytes(
            target: .hash(sha256),
            servers: servers,
            author: author,
            fileExtension: fileExtension,
            signer: signer,
            onProgress: onProgress
        )
    }

    /// Downloads a SHA-256-verified blob from a parsed Blossom URL with automatic server fallback.
    public func blossomDownload(
        url: BlossomUrl,
        servers: [ServerUrl] = [],
        author: PublicKey? = nil,
        extension fileExtension: String? = nil,
        signer: AnySigner? = nil,
        onProgress: (@Sendable (TransferProgress) -> Void)? = nil
    ) async throws -> Data {
        try await downloadBytes(
            target: .url(url),
            servers: servers,
            author: author,
            fileExtension: fileExtension,
            signer: signer,
            onProgress: onProgress
        )
    }

    /// Streams a SHA-256-verified blob by hash chunk by chunk, emitting `.reset(server:)` if the
    /// download falls back to another server after partial bytes were yielded.
    public func blossomDownloadStream(
        sha256: BlobHash,
        servers: [ServerUrl] = [],
        author: PublicKey? = nil,
        extension fileExtension: String? = nil,
        signer: AnySigner? = nil,
        onProgress: (@Sendable (TransferProgress) -> Void)? = nil
    ) -> AsyncThrowingStream<BlossomDownloadChunk, Error> {
        downloadStream(
            target: .hash(sha256),
            servers: servers,
            author: author,
            fileExtension: fileExtension,
            signer: signer,
            onProgress: onProgress
        )
    }

    /// Streams a SHA-256-verified blob from a parsed Blossom URL chunk by chunk, emitting
    /// `.reset(server:)` if the download falls back to another server after partial bytes were
    /// yielded.
    public func blossomDownloadStream(
        url: BlossomUrl,
        servers: [ServerUrl] = [],
        author: PublicKey? = nil,
        extension fileExtension: String? = nil,
        signer: AnySigner? = nil,
        onProgress: (@Sendable (TransferProgress) -> Void)? = nil
    ) -> AsyncThrowingStream<BlossomDownloadChunk, Error> {
        downloadStream(
            target: .url(url),
            servers: servers,
            author: author,
            fileExtension: fileExtension,
            signer: signer,
            onProgress: onProgress
        )
    }

    /// Lists blobs uploaded by `pubkey` on `server` (`GET /list/<pubkey>`).
    public func blossomList(
        on server: ServerUrl,
        pubkey: PublicKey,
        since: Timestamp? = nil,
        until: Timestamp? = nil,
        signer: AnySigner? = nil
    ) async throws -> [BlobDescriptor] {
        let cancel = TransferCancel()
        return try await withTaskCancellationHandler {
            try await packageBlossomList(self, server, pubkey, since, until, signer, cancel)
        } onCancel: {
            cancel.cancel()
        }
    }

    /// Deletes a blob on `server` (`DELETE /<sha256>`).
    public func blossomDelete(
        on server: ServerUrl,
        sha256: BlobHash,
        signer: AnySigner? = nil
    ) async throws {
        let cancel = TransferCancel()
        try await withTaskCancellationHandler {
            try await packageBlossomDelete(self, server, sha256, signer, cancel)
        } onCancel: {
            cancel.cancel()
        }
    }

    private func downloadBytes(
        target: DownloadTarget,
        servers: [ServerUrl],
        author: PublicKey?,
        fileExtension: String?,
        signer: AnySigner?,
        onProgress: (@Sendable (TransferProgress) -> Void)?
    ) async throws -> Data {
        let cancel = TransferCancel()
        let listener = onProgress.map(ClosureProgressListener.init)
        return try await withTaskCancellationHandler {
            try await packageBlossomDownloadBytes(
                self,
                target,
                servers,
                author,
                fileExtension,
                signer,
                listener,
                cancel
            )
        } onCancel: {
            cancel.cancel()
        }
    }

    private func downloadStream(
        target: DownloadTarget,
        servers: [ServerUrl],
        author: PublicKey?,
        fileExtension: String?,
        signer: AnySigner?,
        onProgress: (@Sendable (TransferProgress) -> Void)?
    ) -> AsyncThrowingStream<BlossomDownloadChunk, Error> {
        let cancel = TransferCancel()
        let listener = onProgress.map(ClosureProgressListener.init)
        let puller = DownloadPuller(
            fava: self,
            target: target,
            servers: servers,
            author: author,
            fileExtension: fileExtension,
            signer: signer,
            listener: listener,
            cancel: cancel
        )
        return AsyncThrowingStream(unfolding: { try await puller.next() })
    }
}
