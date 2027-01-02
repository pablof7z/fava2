use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_primitives::{Event, EventId, PublicKey, Tag};

use crate::{KIND_SIMPLE_GROUP_EDIT_METADATA, KIND_SIMPLE_GROUP_METADATA, SimpleGroup};

/// A simple group's display metadata and every original row, including unknown rows.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroupMetadata {
    pub event_id: EventId,
    pub relay_pubkey: PublicKey,
    pub id: String,
    pub name: Option<String>,
    pub picture: Option<String>,
    pub banner: Option<String>,
    pub about: Option<String>,
    pub private: bool,
    pub restricted: bool,
    pub hidden: bool,
    pub closed: bool,
    pub livekit: bool,
    pub supported_kinds: Option<Vec<u16>>,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub tags: Vec<Tag>,
}

impl SimpleGroupMetadata {
    /// Decodes kind-39000 metadata with a nonempty `d` tag. Unreadable optional values are
    /// skipped; every original row is retained in `tags`.
    pub fn from_event(event: &Event) -> Option<Self> {
        if event.kind != KIND_SIMPLE_GROUP_METADATA {
            return None;
        }
        let text = |name: &str| {
            event
                .tags
                .iter()
                .filter(|tag| tag.kind() == name)
                .find_map(Tag::content)
                .map(str::to_owned)
        };
        let flag = |name: &str| event.tags.iter().any(|tag| tag.kind() == name);
        let id = text("d").filter(|id| !id.is_empty())?;
        let mut parents = event
            .tags
            .iter()
            .filter(|tag| tag.kind() == "parent")
            .filter_map(Tag::content)
            .filter(|parent| !parent.is_empty());
        let parent = parents
            .next()
            .filter(|parent| *parent != id && parents.next().is_none())
            .map(str::to_owned);
        Some(Self {
            event_id: event.id,
            relay_pubkey: event.pubkey,
            id,
            name: text("name"),
            picture: text("picture"),
            banner: text("banner"),
            about: text("about"),
            private: flag("private"),
            restricted: flag("restricted"),
            hidden: flag("hidden"),
            closed: flag("closed"),
            livekit: flag("livekit"),
            supported_kinds: event
                .tags
                .iter()
                .find(|tag| tag.kind() == "supported_kinds")
                .map(|tag| {
                    tag.as_slice()[1..]
                        .iter()
                        .filter_map(|kind| kind.parse().ok())
                        .collect()
                }),
            parent,
            children: event
                .tags
                .iter()
                .filter(|tag| tag.kind() == "child")
                .filter_map(Tag::content)
                .map(str::to_owned)
                .collect(),
            tags: event.tags.iter().cloned().collect(),
        })
    }
}

/// A kind-9002 metadata edit; setters replace only their own rows.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroupMetadataEdit(EventBuilder);

impl SimpleGroupMetadataEdit {
    pub(crate) fn new(group: &SimpleGroup, current: Option<&SimpleGroupMetadata>) -> Self {
        let mut tags: Vec<Tag> = current
            .map(|metadata| metadata.tags.clone())
            .unwrap_or_default();
        tags.retain(|tag| tag.kind() != "d");
        if !tags
            .iter()
            .any(|tag| tag.kind() == "h" && tag.content() == Some(group.id()))
        {
            tags.insert(0, Tag::custom("h", [group.id()]));
        }
        Self(
            EventBuilder::new()
                .kind(KIND_SIMPLE_GROUP_EDIT_METADATA)
                .add_tags(tags),
        )
    }

    /// Sets the name; `None` removes the name rows.
    pub fn name(self, value: Option<String>) -> Self {
        self.text("name", value)
    }

    /// Sets the picture URL; `None` removes the picture rows.
    pub fn picture(self, value: Option<String>) -> Self {
        self.text("picture", value)
    }

    /// Sets the banner URL; `None` removes the banner rows.
    pub fn banner(self, value: Option<String>) -> Self {
        self.text("banner", value)
    }

    /// Sets the description; `None` removes the about rows.
    pub fn about(self, value: Option<String>) -> Self {
        self.text("about", value)
    }

    /// Whether only members may read.
    pub fn private(self, value: bool) -> Self {
        self.toggle("private", "public", value)
    }

    /// Whether only members may write.
    pub fn restricted(self, value: bool) -> Self {
        self.flag("restricted", value)
    }

    /// Whether the relay hides metadata from non-members.
    pub fn hidden(self, value: bool) -> Self {
        self.flag("hidden", value)
    }

    /// Whether the relay ignores ordinary join requests.
    pub fn closed(self, value: bool) -> Self {
        self.toggle("closed", "open", value)
    }

    /// Whether the group supports LiveKit rooms.
    pub fn livekit(self, value: bool) -> Self {
        self.flag("livekit", value)
    }

    /// Sets supported kinds. `None` permits every kind; `Some([])` permits none.
    pub fn supported_kinds(self, kinds: Option<Vec<u16>>) -> Self {
        self.replace(
            "supported_kinds",
            kinds.map(|kinds| {
                Tag::custom(
                    "supported_kinds",
                    kinds.into_iter().map(|kind| kind.to_string()),
                )
            }),
        )
    }

    /// Sets the parent id; `None` makes this a root group.
    pub fn parent(self, value: Option<String>) -> Self {
        self.text("parent", value)
    }

    fn text(self, name: &str, value: Option<String>) -> Self {
        self.replace(name, value.map(|value| Tag::custom(name, [value])))
    }

    fn flag(self, name: &str, value: bool) -> Self {
        self.replace(name, value.then(|| Tag::custom(name, [] as [&str; 0])))
    }

    fn toggle(self, when_true: &str, when_false: &str, value: bool) -> Self {
        let chosen = if value { when_true } else { when_false };
        Self(
            self.0
                .retain_tags(|row| row.kind() != when_true && row.kind() != when_false)
                .tag(Tag::custom(chosen, [] as [&str; 0])),
        )
    }

    fn replace(self, name: &str, tag: Option<Tag>) -> Self {
        Self(self.0.retain_tags(|row| row.kind() != name).add_tags(tag))
    }
}

impl EventBuilderExt for SimpleGroupMetadataEdit {
    fn event_builder_mut(&mut self) -> &mut EventBuilder {
        &mut self.0
    }

    fn event_builder(&self) -> &EventBuilder {
        &self.0
    }
}

impl From<SimpleGroupMetadataEdit> for EventBuilder {
    fn from(edit: SimpleGroupMetadataEdit) -> Self {
        edit.0
    }
}
