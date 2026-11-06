import FavaGenerated

extension LiveTick: LiveSource {
    public func listen(_ listener: LiveListener) -> Listening { listen(listener: listener) }
}
