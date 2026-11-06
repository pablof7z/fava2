import FavaGenerated

extension Fava {
    /// The keys the contact lists of `authors` name, as the value a filter's `authors` takes:
    /// `Filter().authors(fava.follows(.live(fava.currentPubkey())))`.
    public func follows(_ authors: PublicKeyValues) -> PublicKeyValues {
        packageFollows(fava: self, authors: authors)
    }
}
