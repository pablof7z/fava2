import FavaGenerated

extension LiveEvent: LiveSource {
    public func listen(_ listener: LiveListener) -> Listening { listen(listener: listener) }
}
