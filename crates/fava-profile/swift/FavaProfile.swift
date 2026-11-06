import FavaGenerated

extension Fava {
    /// The newest kind 0 of `key` as a live profile, `nil` until one is known. Holding the
    /// result keeps the key's kind 0 requested; `@Live` holds it per view.
    public func profile(_ key: PublicKey) -> LiveProfile {
        packageProfile(self, key)
    }
}
