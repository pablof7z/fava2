//! NIP-29 simple-group publishing, management and saved lists.
#![doc = include_str!("../README.md")]

use fava::{Fava, Filter, LiveQuery, PublishBuilder, Values};
use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_primitives::{
    Coordinate, Event, EventId, ParseError, PublicKey, RelayUrl, SingleLetterTag, Tag,
};

mod composition;
mod list;
mod list_read;
mod metadata;
mod reads;

#[cfg(feature = "uniffi")]
mod uniffi;

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

pub use composition::{SimpleGroupQueries, simple_groups_admined_by, simple_groups_membered_by};
pub use list::{List, SavedSimpleGroup};
pub use list_read::{
    SimpleGroupListEditRead, SimpleGroupListEditStatus, saved_simple_group_list,
    saved_simple_group_list_for_edit,
};
pub use metadata::{SimpleGroupMetadata, SimpleGroupMetadataEdit};
pub use reads::{
    SimpleGroupAdmin, SimpleGroupAdmins, SimpleGroupMembers, simple_group_directory,
    simple_groups_on,
};

/// Adds or updates a simple group's user and roles.
pub const KIND_SIMPLE_GROUP_PUT_USER: u16 = 9000;
/// Removes a simple group's user.
pub const KIND_SIMPLE_GROUP_REMOVE_USER: u16 = 9001;
/// Edits a simple group's metadata.
pub const KIND_SIMPLE_GROUP_EDIT_METADATA: u16 = 9002;
/// Deletes an event from a simple group.
pub const KIND_SIMPLE_GROUP_DELETE_EVENT: u16 = 9005;
/// Requests creation of a simple group.
pub const KIND_SIMPLE_GROUP_CREATE_GROUP: u16 = 9007;
/// Deletes a simple group.
pub const KIND_SIMPLE_GROUP_DELETE_GROUP: u16 = 9008;
/// Creates a simple-group invite code.
pub const KIND_SIMPLE_GROUP_CREATE_INVITE: u16 = 9009;
/// Replaces a simple group's ordered pin list.
pub const KIND_SIMPLE_GROUP_UPDATE_PIN_LIST: u16 = 9010;
/// Requests admission to a simple group.
pub const KIND_SIMPLE_GROUP_JOIN_REQUEST: u16 = 9021;
/// Requests departure from a simple group.
pub const KIND_SIMPLE_GROUP_LEAVE_REQUEST: u16 = 9022;
/// A user's saved simple-group list.
pub const KIND_SIMPLE_GROUP_LIST: u16 = 10009;
/// Relay-generated simple-group metadata.
pub const KIND_SIMPLE_GROUP_METADATA: u16 = 39000;
/// Relay-generated simple-group administrators.
pub const KIND_SIMPLE_GROUP_ADMINS: u16 = 39001;
/// Relay-generated simple-group members.
pub const KIND_SIMPLE_GROUP_MEMBERS: u16 = 39002;
/// Relay-generated simple-group role definitions.
pub const KIND_SIMPLE_GROUP_ROLES: u16 = 39003;
/// Relay-generated simple-group AV participants.
pub const KIND_SIMPLE_GROUP_PARTICIPANTS: u16 = 39004;
/// Relay-generated simple-group pins.
pub const KIND_SIMPLE_GROUP_PINS: u16 = 39005;

/// A simple group's id and the fixed relays chosen for it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroup {
    id: String,
    relays: Vec<RelayUrl>,
}

impl SimpleGroup {
    /// A nonempty id and one or more relay URL strings, in the supplied order.
    pub fn new(
        id: impl Into<String>,
        relays: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, ParseError> {
        let id = id.into();
        if id.is_empty() {
            return Err(ParseError::new("simple-group id is empty"));
        }
        let relays: Vec<_> = relays
            .into_iter()
            .map(|relay| RelayUrl::parse(relay.as_ref()))
            .collect::<Result<_, _>>()?;
        if relays.is_empty() {
            return Err(ParseError::new("a simple group needs at least one relay"));
        }
        Ok(Self { id, relays })
    }

    /// The group id, as supplied.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The selected relays, in the supplied order.
    pub fn relays(&self) -> &[RelayUrl] {
        &self.relays
    }

    /// Adds or updates `user` and their relay-defined roles.
    pub fn put_user(
        &self,
        user: PublicKey,
        roles: impl IntoIterator<Item = impl Into<String>>,
    ) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_PUT_USER).tag(Tag::custom(
            "p",
            std::iter::once(user.to_hex()).chain(roles.into_iter().map(Into::into)),
        ))
    }

    /// Removes `user` from the simple group.
    pub fn remove_user(&self, user: PublicKey) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_REMOVE_USER)
            .tag(Tag::public_key(user))
    }

    /// An edit based on the chosen relay's current metadata, preserving its other rows.
    pub fn edit_metadata(&self, current: Option<&SimpleGroupMetadata>) -> SimpleGroupMetadataEdit {
        SimpleGroupMetadataEdit::new(self, current)
    }

    /// Requests deletion of an event from the simple group.
    pub fn delete_event(&self, id: EventId) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_DELETE_EVENT)
            .tag(Tag::custom("e", [id.to_hex()]))
    }

    /// Requests creation of the simple group.
    pub fn create_group(&self) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_CREATE_GROUP)
    }

    /// Requests deletion of the simple group.
    pub fn delete_group(&self) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_DELETE_GROUP)
    }

    /// Creates the supplied invite code.
    pub fn create_invite(&self, code: impl Into<String>) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_CREATE_INVITE)
            .tag(Tag::custom("code", [code.into()]))
    }

    /// Replaces the entire pin list in display order; an empty list clears it.
    pub fn update_pin_list(&self, pins: impl IntoIterator<Item = SimpleGroupPin>) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_UPDATE_PIN_LIST)
            .add_tags(pins.into_iter().map(SimpleGroupPin::tag))
    }

    /// Requests admission, optionally supplying an invite code.
    pub fn join_request(&self, code: Option<&str>) -> EventBuilder {
        let draft = self.management(KIND_SIMPLE_GROUP_JOIN_REQUEST);
        match code {
            Some(code) => draft.tag(Tag::custom("code", [code])),
            None => draft,
        }
    }

    /// Requests departure from the simple group.
    pub fn leave_request(&self) -> EventBuilder {
        self.management(KIND_SIMPLE_GROUP_LEAVE_REQUEST)
    }

    fn management(&self, kind: u16) -> EventBuilder {
        EventBuilder::new().kind(kind).tag(self.h_tag())
    }

    fn h_tag(&self) -> Tag {
        Tag::custom("h", [self.id.clone()])
    }
}

/// Publishes a draft into one simple group or a collection of group references.
///
/// Each absent `h` row is appended once. Existing draft fields and rows are retained. The
/// returned native publication builder targets only the selected groups' relays; the caller
/// starts it and may choose another session with its ordinary setters.
pub trait SimpleGroupPublish {
    /// Prepares a draft for the selected group(s) and returns a [`PublishBuilder`] restricted to
    /// their relays.
    ///
    /// Only drafts ([`EventBuilder`] or typed wrappers implementing [`EventBuilderExt`] and
    /// converting into [`EventBuilder`]) are accepted. A finalized [`Event`] or `&Event` is
    /// rejected at compile time so it cannot be re-authored under the publishing session's keys by
    /// mistake; publish an already-signed event directly with
    /// `fava.publish(event).only_on_relays(...)`.
    ///
    /// ```
    /// # use fava::Fava;
    /// # use fava_event_builder::EventBuilder;
    /// # use fava_simple_groups::{SimpleGroup, SimpleGroupPublish};
    /// fn accept(fava: &Fava, group: &SimpleGroup) {
    ///     let _ = group.publish(fava, EventBuilder::new().kind(9).set_content("hello"));
    ///     let _ = group.publish(fava, group.edit_metadata(None).name(Some("Pizza".into())));
    /// }
    /// ```
    ///
    /// ```compile_fail,E0277
    /// # use fava::Fava;
    /// # use fava_event_builder::EventBuilder;
    /// # use fava_primitives::PublicKey;
    /// # use fava_simple_groups::{SimpleGroup, SimpleGroupPublish};
    /// fn reject_owned(fava: &Fava, group: &SimpleGroup) {
    ///     let event = EventBuilder::new()
    ///         .kind(9)
    ///         .finalize(PublicKey::from_byte_array([1; 32]))
    ///         .unwrap();
    ///     let _ = group.publish(fava, event);
    /// }
    /// ```
    ///
    /// ```compile_fail,E0277
    /// # use fava::Fava;
    /// # use fava_event_builder::EventBuilder;
    /// # use fava_primitives::PublicKey;
    /// # use fava_simple_groups::{SimpleGroup, SimpleGroupPublish};
    /// fn reject_borrowed(fava: &Fava, group: &SimpleGroup) {
    ///     let event = EventBuilder::new()
    ///         .kind(9)
    ///         .finalize(PublicKey::from_byte_array([1; 32]))
    ///         .unwrap();
    ///     let _ = group.publish(fava, &event);
    /// }
    /// ```
    fn publish(
        &self,
        fava: &Fava,
        draft: impl EventBuilderExt + Into<EventBuilder>,
    ) -> PublishBuilder;
}

impl SimpleGroupPublish for SimpleGroup {
    fn publish(
        &self,
        fava: &Fava,
        draft: impl EventBuilderExt + Into<EventBuilder>,
    ) -> PublishBuilder {
        publish_groups(std::iter::once(self), fava, draft.into())
    }
}

impl SimpleGroupPublish for [&SimpleGroup] {
    fn publish(
        &self,
        fava: &Fava,
        draft: impl EventBuilderExt + Into<EventBuilder>,
    ) -> PublishBuilder {
        publish_groups(self.iter().copied(), fava, draft.into())
    }
}

impl<const N: usize> SimpleGroupPublish for [&SimpleGroup; N] {
    fn publish(
        &self,
        fava: &Fava,
        draft: impl EventBuilderExt + Into<EventBuilder>,
    ) -> PublishBuilder {
        self.as_slice().publish(fava, draft)
    }
}

impl SimpleGroupPublish for Vec<&SimpleGroup> {
    fn publish(
        &self,
        fava: &Fava,
        draft: impl EventBuilderExt + Into<EventBuilder>,
    ) -> PublishBuilder {
        self.as_slice().publish(fava, draft)
    }
}

fn publish_groups<'a>(
    groups: impl IntoIterator<Item = &'a SimpleGroup>,
    fava: &Fava,
    mut draft: EventBuilder,
) -> PublishBuilder {
    let mut relays = Vec::new();
    for group in groups {
        if !draft
            .tags()
            .iter()
            .any(|tag| tag.kind() == "h" && tag.content() == Some(group.id()))
        {
            draft = draft.tag(group.h_tag());
        }
        relays.extend_from_slice(group.relays());
    }
    fava.publish(draft).only_on_relays(relays)
}

/// A pin identifying a regular event or an addressable event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SimpleGroupPin {
    Event(EventId),
    Coordinate(Coordinate),
}

impl From<EventId> for SimpleGroupPin {
    fn from(id: EventId) -> Self {
        Self::Event(id)
    }
}

impl From<Coordinate> for SimpleGroupPin {
    fn from(coordinate: Coordinate) -> Self {
        Self::Coordinate(coordinate)
    }
}

impl SimpleGroupPin {
    fn tag(self) -> Tag {
        match self {
            Self::Event(id) => Tag::custom("e", [id.to_hex()]),
            Self::Coordinate(coordinate) => Tag::coordinate(&coordinate, None),
        }
    }
}

/// A new event filter whose `h` field follows `ids`; add the desired kinds and other fields.
pub fn simple_group_filter(ids: impl Values<String>) -> Filter {
    Filter::new().custom_tags(SingleLetterTag::from_char('h').unwrap(), ids)
}

/// The kind-10009 lists of `authors`, including live or nested author sets.
pub fn simple_group_list(authors: impl Values<PublicKey>) -> Filter {
    Filter::new().kinds(KIND_SIMPLE_GROUP_LIST).authors(authors)
}

/// Public saved-group rows with their saver; each readable row keeps its own relay.
pub fn saved_simple_groups(event: &Event) -> Vec<(PublicKey, SimpleGroup)> {
    if event.kind != KIND_SIMPLE_GROUP_LIST {
        return Vec::new();
    }
    event
        .tags
        .iter()
        .filter_map(list::group_from_tag)
        .map(|group| (event.pubkey, group))
        .collect()
}

/// A live query of saved simple groups, retaining who saved each group.
pub fn simple_groups_saved_by(
    fava: &Fava,
    authors: impl Values<PublicKey>,
) -> LiveQuery<(PublicKey, SimpleGroup)> {
    fava.subscribe(simple_group_list(authors))
        .flat_map(saved_simple_groups)
}

#[cfg(test)]
mod tests;
