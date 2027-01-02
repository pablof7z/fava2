import FavaGenerated

extension LiveSimpleGroupMetadata: LiveSource {}
extension LiveSimpleGroupAdmins: LiveSource {}
extension LiveSimpleGroupMembers: LiveSource {}
extension LiveSimpleGroupList: LiveSource {}
extension LiveSimpleGroupListEditStatus: LiveSource {}

extension SimpleGroupAdmin: Equatable, Hashable {
    public static func == (lhs: SimpleGroupAdmin, rhs: SimpleGroupAdmin) -> Bool {
        lhs.pubkey == rhs.pubkey && lhs.roles == rhs.roles
    }

    public func hash(into hasher: inout Hasher) {
        hasher.combine(pubkey)
        hasher.combine(roles)
    }
}

extension SimpleGroupMetadata {
    public static func fromEvent(_ event: Event) -> SimpleGroupMetadata? {
        packageSimpleGroupMetadataFromEvent(event)
    }
}

extension SimpleGroupAdmins {
    public static func fromEvent(_ event: Event) -> SimpleGroupAdmins? {
        packageSimpleGroupAdminsFromEvent(event)
    }
}

extension SimpleGroupMembers {
    public static func fromEvent(_ event: Event) -> SimpleGroupMembers? {
        packageSimpleGroupMembersFromEvent(event)
    }
}
