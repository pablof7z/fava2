//! The widgets for live (`Fava::profile`) and static (`Profile`) kind-0 profiles (A140).
//!
//! `LiveProfileCard` holds only a `Weak<Live<Option<Profile>>>`, so the screen never keeps the
//! underlying kind-0 subscription alive after its variable drops. `ProfileCard` draws static
//! `Profile` values with the same card layout.

use std::any::Any;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use fava_event_builder::EventBuilderExt;
use fava_live::{Changes, Live};
use fava_nip19::Nip19;
use fava_primitives::PublicKey;
use fava_profile::Profile;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};
use unicode_width::UnicodeWidthChar;

use super::ProfileDraft;
use crate::bindings::card::{
    AMBER, BAR, BG, BLUE, DIM, FG, GREEN, Selection, badge, blank, bold, pad, row, short_id, styled,
};
use crate::bindings::objects::app;
use crate::value::{AppObject, LiveView, Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

/// Maximum display columns for a profile name on a status-bar chip.
const CHIP_NAME_MAX: usize = 20;

/// The eight NIP profile keys rendered in dedicated slots rather than as extra custom keys.
const NAMED_KEYS: [&str; 8] = [
    "name",
    "display_name",
    "about",
    "picture",
    "banner",
    "website",
    "nip05",
    "lud16",
];

/// A plain snapshot of a live profile for card rendering.
pub(crate) struct ProfileFrame {
    pub(crate) key: Option<PublicKey>,
    pub(crate) profile: Option<Profile>,
    pub(crate) dropped: bool,
}

impl AppObject for ProfileFrame {
    fn type_name(&self) -> &'static str {
        "Profile"
    }

    fn render(&self) -> serde_json::Value {
        match &self.profile {
            Some(profile) => {
                serde_json::to_value(profile.event_builder()).expect("a draft serializes")
            }
            None => serde_json::Value::Null,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Per-instance widget attached to the `LiveView` returned by `Fava::profile(key)`.
pub(crate) struct LiveProfileCard {
    key: PublicKey,
    live: Weak<Live<Option<Profile>>>,
}

impl LiveProfileCard {
    pub(crate) fn new(key: PublicKey, live: Weak<Live<Option<Profile>>>) -> Self {
        Self { key, live }
    }
}

/// Widget registered on the `Profile` type for static profile values.
pub(crate) struct ProfileCard;

struct ProfileView<'a> {
    key: Option<PublicKey>,
    profile: Option<&'a Profile>,
    dropped: bool,
}

fn npub(key: PublicKey) -> String {
    fava_nip19::encode(&Nip19::Npub(key)).expect("a public key encodes as npub")
}

fn draft_pubkey(profile: &Profile) -> Option<PublicKey> {
    serde_json::to_value(profile.event_builder())
        .ok()?
        .get("pubkey")?
        .as_str()
        .and_then(|hex| PublicKey::from_hex(hex).ok())
}

/// Collapses line breaks/tabs, strips control characters, and normalizes whitespace to one line.
fn sanitize_inline(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|character| {
            if matches!(character, '\n' | '\r' | '\t') {
                ' '
            } else {
                character
            }
        })
        .filter(|character| !character.is_control())
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Preserves explicit line breaks in a bio while stripping control characters.
fn sanitize_bio(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    normalized
        .chars()
        .filter_map(|character| match character {
            '\n' => Some('\n'),
            '\t' => Some(' '),
            character if character.is_control() => None,
            character => Some(character),
        })
        .collect()
}

fn truncate_columns(text: &str, max_columns: usize) -> String {
    let total: usize = text
        .chars()
        .map(|character| character.width().unwrap_or(0))
        .sum();
    if total <= max_columns {
        return text.to_owned();
    }
    let limit = max_columns.saturating_sub(1);
    let mut output = String::new();
    let mut used = 0;
    for character in text.chars() {
        let width = character.width().unwrap_or(0);
        if used + width > limit {
            break;
        }
        output.push(character);
        used += width;
    }
    output.push('…');
    output
}

fn push_broken_word(
    word: &str,
    max_width: usize,
    out: &mut Vec<String>,
    current: &mut String,
    used: &mut usize,
) {
    for character in word.chars() {
        let width = character.width().unwrap_or(0);
        if *used > 0 && *used + width > max_width {
            out.push(std::mem::take(current));
            *used = 0;
        }
        current.push(character);
        *used += width;
    }
}

/// Word-wraps `text` to `max_width` display columns while preserving paragraph breaks.
fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut out = Vec::new();
    for raw_line in text.trim_matches('\n').split('\n') {
        let trimmed = raw_line.trim_end();
        if trimmed.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut used = 0;
        for word in trimmed.split_whitespace() {
            let word_width: usize = word
                .chars()
                .map(|character| character.width().unwrap_or(0))
                .sum();
            if used == 0 {
                if word_width <= max_width {
                    current.push_str(word);
                    used = word_width;
                } else {
                    push_broken_word(word, max_width, &mut out, &mut current, &mut used);
                }
            } else if used + 1 + word_width <= max_width {
                current.push(' ');
                current.push_str(word);
                used += 1 + word_width;
            } else {
                out.push(std::mem::take(&mut current));
                used = 0;
                if word_width <= max_width {
                    current.push_str(word);
                    used = word_width;
                } else {
                    push_broken_word(word, max_width, &mut out, &mut current, &mut used);
                }
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    out
}

fn non_empty_inline(value: Option<String>) -> Option<String> {
    value
        .map(|text| sanitize_inline(&text))
        .filter(|text| !text.is_empty())
}

fn format_custom_value(value: serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => {
            let clean = sanitize_inline(&text);
            (!clean.is_empty()).then_some(clean)
        }
        other => Some(sanitize_inline(&other.to_string())),
    }
}

/// Sorted custom JSON keys in `profile`'s content (excluding the 8 named NIP keys), each read
/// through `Profile::get(key)` so tags win consistently with `fava-profile`.
fn custom_fields(profile: &Profile) -> Vec<(String, String)> {
    let Ok(serde_json::Value::Object(map)) =
        serde_json::from_str::<serde_json::Value>(profile.content())
    else {
        return Vec::new();
    };
    let keys: BTreeSet<String> = map
        .into_iter()
        .map(|(key, _)| key)
        .filter(|key| !NAMED_KEYS.contains(&key.as_str()))
        .collect();
    let mut fields = Vec::new();
    for key in keys {
        let Some(value) = profile.get(&key).and_then(format_custom_value) else {
            continue;
        };
        let label = sanitize_inline(&key);
        if !label.is_empty() {
            fields.push((label, value));
        }
    }
    fields
}

fn render_chip(view: &ProfileView<'_>) -> Vec<Span<'static>> {
    let short_npub = view.key.map(|key| short_id(&npub(key)));
    match view.profile {
        None => {
            let label = short_npub.unwrap_or_else(|| "profile".to_owned());
            vec![bold("◌", AMBER), styled(format!(" {label}"), FG)]
        }
        Some(profile) => {
            let raw_label = non_empty_inline(profile.name_to_show())
                .or(short_npub)
                .unwrap_or_else(|| "profile".to_owned());
            let label = truncate_columns(&raw_label, CHIP_NAME_MAX);
            vec![bold("●", GREEN), styled(format!(" {label}"), FG)]
        }
    }
}

fn render_summary(view: &ProfileView<'_>) -> Vec<Span<'static>> {
    let prefix = if view.dropped { "dropped, " } else { "" };
    let short_npub = view.key.map(|key| short_id(&npub(key)));
    match view.profile {
        None => {
            let who = short_npub.unwrap_or_else(|| "profile".to_owned());
            vec![Span::raw(format!("{prefix}{who}, no profile received"))]
        }
        Some(profile) => {
            let who = non_empty_inline(profile.name_to_show())
                .or_else(|| short_npub.clone())
                .unwrap_or_else(|| "profile".to_owned());
            let nip05 = non_empty_inline(profile.nip05());
            let detail = match (nip05, short_npub) {
                (Some(nip05), _) => Some(nip05),
                (None, Some(short)) if short != who => Some(short),
                _ => None,
            };
            let text = match detail {
                Some(detail) => format!("{prefix}{who} ({detail})"),
                None => format!("{prefix}{who}"),
            };
            vec![Span::raw(text)]
        }
    }
}

fn render_lines(view: &ProfileView<'_>, focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
    let selection = Selection(focus);
    let full_npub = view.key.map(npub);
    let short_npub = full_npub.as_deref().map(short_id);

    let (badge_word, badge_colour) = if view.dropped {
        ("dropped", DIM)
    } else if view.profile.is_some() {
        ("profile", GREEN)
    } else {
        ("waiting", AMBER)
    };

    let primary_name = view
        .profile
        .and_then(|profile| non_empty_inline(profile.name_to_show()))
        .or_else(|| short_npub.clone())
        .unwrap_or_else(|| "Profile".to_owned());

    let secondary_handle = view.profile.and_then(|profile| {
        let display = non_empty_inline(profile.display_name())?;
        let name = non_empty_inline(profile.name())?;
        (display != name).then_some(name)
    });

    let nip05 = view
        .profile
        .and_then(|profile| non_empty_inline(profile.nip05()));

    let mut title_left = vec![
        selection.margin(0, " "),
        badge(badge_word, badge_colour),
        Span::raw("  "),
        bold(primary_name.clone(), FG),
    ];
    if let Some(handle) = secondary_handle {
        title_left.push(styled(format!("  @{handle}"), DIM));
    }

    let title_right = if let Some(nip05) = &nip05 {
        vec![styled(nip05.clone(), BLUE), Span::raw(" ")]
    } else if let Some(short) = &short_npub
        && short != &primary_name
    {
        vec![styled(short.clone(), DIM), Span::raw(" ")]
    } else {
        Vec::new()
    };

    let mut lines = vec![row(
        title_left,
        title_right,
        width,
        selection.background(0, BAR),
    )];

    match view.profile {
        None => {
            lines.push(blank(width));
            if let (Some(full_npub), Some(key)) = (full_npub, view.key) {
                let label_width = 8;
                lines.push(row(
                    vec![
                        styled(format!("  {}", pad("npub", label_width)), DIM),
                        styled(full_npub, FG),
                    ],
                    Vec::new(),
                    width,
                    BG,
                ));
                lines.push(row(
                    vec![
                        styled(format!("  {}", pad("pubkey", label_width)), DIM),
                        styled(key.to_hex(), DIM),
                    ],
                    Vec::new(),
                    width,
                    BG,
                ));
                lines.push(blank(width));
            }
            lines.push(row(
                vec![styled("  waiting for kind 0 metadata", DIM)],
                Vec::new(),
                width,
                BG,
            ));
            lines.push(blank(width));
        }
        Some(profile) => {
            let bio = profile
                .about()
                .map(|text| sanitize_bio(&text))
                .filter(|text| !text.trim().is_empty());

            let mut fields: Vec<(String, String, Color)> = Vec::new();
            for (label, value, colour) in [
                ("nip05", nip05, BLUE),
                ("lud16", non_empty_inline(profile.lud16()), FG),
                ("website", non_empty_inline(profile.website()), FG),
                ("picture", non_empty_inline(profile.picture()), FG),
                ("banner", non_empty_inline(profile.banner()), FG),
            ] {
                if let Some(value) = value {
                    fields.push((label.to_owned(), value, colour));
                }
            }
            for (key, value) in custom_fields(profile) {
                fields.push((key, value, FG));
            }
            if let (Some(full_npub), Some(key)) = (full_npub, view.key) {
                fields.push(("npub".to_owned(), full_npub, FG));
                fields.push(("pubkey".to_owned(), key.to_hex(), DIM));
            }

            let has_bio = bio.is_some();
            let has_fields = !fields.is_empty();
            let has_name = non_empty_inline(profile.name_to_show()).is_some();

            if !has_bio && !has_fields {
                lines.push(blank(width));
                if !has_name {
                    lines.push(row(
                        vec![styled("  no profile fields set", DIM)],
                        Vec::new(),
                        width,
                        BG,
                    ));
                    lines.push(blank(width));
                }
                return lines;
            }

            lines.push(blank(width));
            if let Some(bio) = bio {
                let bio_width = width.saturating_sub(4).max(1);
                for bio_line in wrap_text(&bio, bio_width) {
                    lines.push(row(
                        vec![Span::raw("  "), styled(bio_line, FG)],
                        Vec::new(),
                        width,
                        BG,
                    ));
                }
                if has_fields {
                    lines.push(blank(width));
                }
            }
            if has_fields {
                let label_width = fields
                    .iter()
                    .map(|(label, _, _)| label.chars().count())
                    .max()
                    .unwrap_or(0)
                    .clamp(8, 20);
                for (label, value, colour) in fields {
                    lines.push(row(
                        vec![
                            styled(format!("  {}  ", pad(&label, label_width)), DIM),
                            styled(value, colour),
                        ],
                        Vec::new(),
                        width,
                        BG,
                    ));
                }
            }
            lines.push(blank(width));
        }
    }

    lines
}

impl Widget for LiveProfileCard {
    type State = ProfileFrame;

    fn state(value: &Value) -> Option<&ProfileFrame> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref::<ProfileFrame>(),
            _ => None,
        }
    }

    fn kept(&self, _value: &Value) -> Option<Value> {
        let key = self.key;
        let initial = self
            .live
            .upgrade()
            .and_then(|live| live.snapshot().as_ref().clone());
        let last = Arc::new(Mutex::new(initial));
        let read_live = Weak::clone(&self.live);
        let read_last = Arc::clone(&last);
        let watch_live = Weak::clone(&self.live);
        let view = LiveView::changing(
            move || match read_live.upgrade() {
                Some(live) => {
                    let profile = live.snapshot().as_ref().clone();
                    *read_last.lock().unwrap_or_else(PoisonError::into_inner) = profile.clone();
                    app(ProfileFrame {
                        key: Some(key),
                        profile,
                        dropped: false,
                    })
                }
                None => {
                    let profile = read_last
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone();
                    app(ProfileFrame {
                        key: Some(key),
                        profile,
                        dropped: true,
                    })
                }
            },
            move || match watch_live.upgrade() {
                Some(live) => vec![live.changes()],
                None => Vec::new(),
            },
        );
        Some(Value::Native(Native::Live(view)))
    }

    fn chip(&self, frame: &ProfileFrame, _: Pulse) -> Vec<Span<'static>> {
        render_chip(&ProfileView {
            key: frame.key,
            profile: frame.profile.as_ref(),
            dropped: frame.dropped,
        })
    }

    fn ends_when_dropped(&self) -> bool {
        true
    }

    fn height(&self, frame: &ProfileFrame, _: usize, width: u16) -> u16 {
        let count = render_lines(
            &ProfileView {
                key: frame.key,
                profile: frame.profile.as_ref(),
                dropped: frame.dropped,
            },
            None,
            usize::from(width),
        )
        .len();
        u16::try_from(count).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        frame: &ProfileFrame,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(render_lines(
            &ProfileView {
                key: frame.key,
                profile: frame.profile.as_ref(),
                dropped: frame.dropped,
            },
            focus,
            usize::from(area.width),
        ))
        .render(area, buffer);
    }

    fn rows(&self, _: &ProfileFrame, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![
                Action::new('d', "drop", format!("drop({variable})")),
                Action::new('x', "hide", format!("/hide {variable}")),
            ],
        }]
    }

    fn done(&self, frame: &ProfileFrame) -> bool {
        frame.dropped
    }

    fn summary(&self, frame: &ProfileFrame) -> Vec<Span<'static>> {
        render_summary(&ProfileView {
            key: frame.key,
            profile: frame.profile.as_ref(),
            dropped: frame.dropped,
        })
    }
}

impl Widget for ProfileCard {
    type State = ProfileDraft;

    fn state(value: &Value) -> Option<&ProfileDraft> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref::<ProfileDraft>(),
            _ => None,
        }
    }

    fn chip(&self, draft: &ProfileDraft, _: Pulse) -> Vec<Span<'static>> {
        render_chip(&ProfileView {
            key: draft_pubkey(&draft.0),
            profile: Some(&draft.0),
            dropped: false,
        })
    }

    fn ends_when_dropped(&self) -> bool {
        false
    }

    fn height(&self, draft: &ProfileDraft, _: usize, width: u16) -> u16 {
        let count = render_lines(
            &ProfileView {
                key: draft_pubkey(&draft.0),
                profile: Some(&draft.0),
                dropped: false,
            },
            None,
            usize::from(width),
        )
        .len();
        u16::try_from(count).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        draft: &ProfileDraft,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(render_lines(
            &ProfileView {
                key: draft_pubkey(&draft.0),
                profile: Some(&draft.0),
                dropped: false,
            },
            focus,
            usize::from(area.width),
        ))
        .render(area, buffer);
    }

    fn rows(&self, _: &ProfileDraft, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![Action::new('x', "hide", format!("/hide {variable}"))],
        }]
    }

    fn done(&self, _: &ProfileDraft) -> bool {
        false
    }

    fn summary(&self, draft: &ProfileDraft) -> Vec<Span<'static>> {
        render_summary(&ProfileView {
            key: draft_pubkey(&draft.0),
            profile: Some(&draft.0),
            dropped: false,
        })
    }

    fn changes(&self, _: &ProfileDraft) -> Vec<Changes> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;
    use std::time::Duration;

    use fava::Fava;
    use fava_event_builder::EventBuilder;
    use fava_event_store::EventStore;
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_primitives::{RelayUrl, Tag};
    use fava_profile::FavaProfile;
    use fava_publications_store_memory::MemoryPublicationStore;
    use fava_relay::ClientMessage;
    use fava_relay_pools::FavaRelayPools;
    use fava_router_app::AppRouter;
    use fava_transport_mock::MockTransport;

    use super::*;

    fn alice_key() -> PublicKey {
        PublicKey::from_byte_array([0x11; 32])
    }

    fn pulse() -> Pulse {
        Pulse::new(Duration::ZERO)
    }

    fn render_buffer<W: Widget>(widget: &W, state: &W::State, width: u16) -> Vec<String> {
        let height = widget.height(state, 0, width);
        let area = Rect::new(0, 0, width, height);
        let mut buffer = Buffer::empty(area);
        widget.draw(state, pulse(), 0, None, area, &mut buffer);
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    fn chip_text(spans: Vec<Span<'static>>) -> String {
        spans
            .into_iter()
            .map(|span| span.content.into_owned())
            .collect()
    }

    fn summary_text(spans: Vec<Span<'static>>) -> String {
        spans
            .into_iter()
            .map(|span| span.content.into_owned())
            .collect()
    }

    #[test]
    fn waiting_state_shows_npub_pubkey_and_waiting_message() {
        let key = alice_key();
        let full_npub = npub(key);
        let short = short_id(&full_npub);
        let card = LiveProfileCard::new(key, Weak::new());
        let frame = ProfileFrame {
            key: Some(key),
            profile: None,
            dropped: false,
        };

        let chip = card.chip(&frame, pulse());
        assert_eq!(chip[0].style.fg, Some(AMBER));
        assert_eq!(chip_text(chip), format!("◌ {short}"));

        let lines = render_buffer(&card, &frame, 90);
        let joined = lines.join("\n");
        assert!(joined.contains("WAITING"), "{joined}");
        assert!(joined.contains(&short), "{joined}");
        assert!(joined.contains(&full_npub), "{joined}");
        assert!(joined.contains(&key.to_hex()), "{joined}");
        assert!(joined.contains("waiting for kind 0 metadata"), "{joined}");
        assert!(!card.done(&frame));
        assert!(card.ends_when_dropped());
        assert_eq!(
            summary_text(card.summary(&frame)),
            format!("{short}, no profile received")
        );
    }

    #[test]
    fn populated_state_shows_all_fields_handle_custom_keys_and_tag_precedence() {
        let key = alice_key();
        let event = EventBuilder::new()
            .kind(0)
            .set_content(
                r#"{
                    "name": "alice",
                    "display_name": "Alice Smith",
                    "about": "First paragraph line.\nSecond line of a longer bio that wraps cleanly.",
                    "nip05": "alice@example.com",
                    "lud16": "alice@getalby.com",
                    "website": "https://alice.example",
                    "picture": "https://alice.example/pic.png",
                    "banner": "https://alice.example/banner.png",
                    "pronouns": "content-pronouns",
                    "bot": true,
                    "very_long_custom_profile_key": "separated"
                }"#,
            )
            .tag(Tag::custom("pronouns", ["she/her"]))
            .finalize(key)
            .unwrap();
        let profile = Profile::from(&event);
        let card = LiveProfileCard::new(key, Weak::new());
        let frame = ProfileFrame {
            key: Some(key),
            profile: Some(profile),
            dropped: false,
        };

        let chip = card.chip(&frame, pulse());
        assert_eq!(chip[0].style.fg, Some(GREEN));
        assert_eq!(chip_text(chip), "● Alice Smith");

        let lines = render_buffer(&card, &frame, 100);
        let joined = lines.join("\n");
        assert!(joined.contains("PROFILE"), "{joined}");
        assert!(joined.contains("Alice Smith"), "{joined}");
        assert!(joined.contains("@alice"), "{joined}");
        assert!(joined.contains("alice@example.com"), "{joined}");
        assert!(joined.contains("alice@getalby.com"), "{joined}");
        assert!(joined.contains("https://alice.example"), "{joined}");
        assert!(joined.contains("https://alice.example/pic.png"), "{joined}");
        assert!(
            joined.contains("https://alice.example/banner.png"),
            "{joined}"
        );
        assert!(joined.contains("First paragraph line."), "{joined}");
        // Tag wins over content JSON via Profile::get(key).
        assert!(joined.contains("she/her"), "{joined}");
        assert!(!joined.contains("content-pronouns"), "{joined}");
        assert!(
            joined.contains("bot") && joined.contains("true"),
            "{joined}"
        );
        // Sorted custom keys: `bot` appears before `pronouns`, and long keys keep a 2-space gap.
        assert!(joined.find("bot").unwrap() < joined.find("pronouns").unwrap());
        assert!(
            joined.contains("very_long_custom_profile_key  separated"),
            "{joined}"
        );
        assert!(joined.contains(&npub(key)), "{joined}");
        assert!(joined.contains(&key.to_hex()), "{joined}");
        assert_eq!(
            summary_text(card.summary(&frame)),
            "Alice Smith (alice@example.com)"
        );
    }

    #[test]
    fn fallbacks_empty_profile_and_distinct_handle_rules() {
        // Static empty profile with no key.
        let empty = ProfileDraft(Profile::new());
        assert_eq!(chip_text(ProfileCard.chip(&empty, pulse())), "● profile");
        let empty_text = render_buffer(&ProfileCard, &empty, 60).join("\n");
        assert!(empty_text.contains("PROFILE") && empty_text.contains("Profile"));
        assert!(empty_text.contains("no profile fields set"), "{empty_text}");
        assert!(!ProfileCard.ends_when_dropped());
        assert!(!ProfileCard.done(&empty));
        assert!(ProfileCard.changes(&empty).is_empty());

        // Same display_name and name must not duplicate `@name`.
        let same = ProfileDraft(Profile::new().set_name("pablo").set_display_name("pablo"));
        let same_text = render_buffer(&ProfileCard, &same, 60).join("\n");
        assert!(!same_text.contains("@pablo"), "{same_text}");

        // Live profile loaded with no name falls back to short npub.
        let key = alice_key();
        let short = short_id(&npub(key));
        let card = LiveProfileCard::new(key, Weak::new());
        let nameless = ProfileFrame {
            key: Some(key),
            profile: Some(Profile::new().set_about("just a bio")),
            dropped: false,
        };
        assert_eq!(
            chip_text(card.chip(&nameless, pulse())),
            format!("● {short}")
        );
    }

    #[test]
    fn chip_sanitizes_control_chars_and_truncates_long_names() {
        let noisy = ProfileDraft(
            Profile::new().set_display_name("Alice\n\x1b[31m\tLongNameExceedingTwentyColumns"),
        );
        let text = chip_text(ProfileCard.chip(&noisy, pulse()));
        assert!(!text.contains('\n'), "{text:?}");
        assert!(!text.contains('\x1b'), "{text:?}");
        assert!(!text.contains('\t'), "{text:?}");
        assert!(text.ends_with('…'), "{text:?}");
        let name_part = text.strip_prefix("● ").unwrap();
        let columns: usize = name_part.chars().map(|c| c.width().unwrap_or(0)).sum();
        assert!(columns <= CHIP_NAME_MAX, "columns={columns}: {name_part:?}");
    }

    #[test]
    fn multiline_bio_height_matches_drawn_rows_across_widths() {
        let draft = ProfileDraft(
            Profile::new()
                .set_name("Alice")
                .set_about("One two three four five six seven eight nine ten\n\nSecond paragraph with a verylongunbrokenwordinside."),
        );
        for width in [20_u16, 32, 60, 100] {
            let expected_lines = render_lines(
                &ProfileView {
                    key: None,
                    profile: Some(&draft.0),
                    dropped: false,
                },
                None,
                usize::from(width),
            );
            let height = ProfileCard.height(&draft, 0, width);
            assert_eq!(usize::from(height), expected_lines.len(), "width={width}");
            let rendered = render_buffer(&ProfileCard, &draft, width);
            assert_eq!(rendered.len(), usize::from(height));
        }
    }

    #[tokio::test]
    async fn kept_follows_live_updates_from_none_to_v1_to_v2_and_drop() {
        let key = alice_key();
        let source = fava_live::Value::new(None::<Profile>);
        let live = Arc::new(source.live());
        let card = LiveProfileCard::new(key, Arc::downgrade(&live));

        let Value::Native(Native::Live(view)) = card.kept(&Value::Null).unwrap() else {
            panic!("kept must return a LiveView");
        };

        // Initial state: None (waiting).
        let frame0 = view.read();
        let state0 = LiveProfileCard::state(&frame0).unwrap();
        assert!(state0.profile.is_none());
        assert!(!card.done(state0));

        // Update 1: Some(v1).
        let mut cursors = view.changes();
        assert_eq!(cursors.len(), 1);
        source
            .set(Some(Profile::new().set_name("Alice v1")))
            .unwrap();
        cursors[0].changed().await.unwrap();
        let frame1 = view.read();
        let state1 = LiveProfileCard::state(&frame1).unwrap();
        assert_eq!(
            state1.profile.as_ref().and_then(Profile::name).as_deref(),
            Some("Alice v1")
        );
        assert_eq!(chip_text(card.chip(state1, pulse())), "● Alice v1");

        // Update 2: Some(v2).
        let mut cursors = view.changes();
        source
            .set(Some(
                Profile::new()
                    .set_name("alice")
                    .set_display_name("Alice v2")
                    .set_nip05("alice@example.com"),
            ))
            .unwrap();
        cursors[0].changed().await.unwrap();
        let frame2 = view.read();
        let state2 = LiveProfileCard::state(&frame2).unwrap();
        assert_eq!(
            state2
                .profile
                .as_ref()
                .and_then(Profile::name_to_show)
                .as_deref(),
            Some("Alice v2")
        );

        // Dropping the strong Live marks the frame dropped while preserving the last profile.
        drop(live);
        let dropped_frame = view.read();
        let dropped_state = LiveProfileCard::state(&dropped_frame).unwrap();
        assert!(card.done(dropped_state));
        assert_eq!(
            summary_text(card.summary(dropped_state)),
            "dropped, Alice v2 (alice@example.com)"
        );
    }

    #[tokio::test]
    async fn dropping_profile_sends_close_while_screen_holds_weak_view_and_cursor() {
        let transport = MockTransport::new();
        let url = RelayUrl::parse("wss://profile-lifetime.example").unwrap();
        let relay = transport.relay(&url);
        relay.stepped(true);
        relay.silent(true);
        let fava = Fava::builder(
            MemoryPublicationStore::new(),
            Arc::new(EventStore::new(MemoryStoreBackend::new(
                NonZeroUsize::new(100).unwrap(),
            ))),
            FavaRelayPools::builder(Arc::new(transport)),
        )
        .routers([AppRouter::build([url])])
        .build()
        .unwrap();

        let key = alice_key();
        let live = Arc::new(fava.profile(key).start().live());
        let card = LiveProfileCard::new(key, Arc::downgrade(&live));
        let Value::Native(Native::Live(view)) = card.kept(&Value::Null).unwrap() else {
            panic!("kept must return a LiveView");
        };

        // Relay receives the kind-0 REQ.
        tokio::time::timeout(Duration::from_secs(2), relay.next_connect())
            .await
            .unwrap()
            .accept();
        let request = tokio::time::timeout(Duration::from_secs(2), relay.next_write())
            .await
            .unwrap()
            .finish();
        let ClientMessage::Req {
            subscription_id: request_id,
            ..
        } = request
        else {
            panic!("expected kind-0 REQ, got {request:?}");
        };

        // Screen holds both the weak view and an active Changes cursor.
        let cursors = view.changes();
        assert_eq!(cursors.len(), 1);
        let initial = view.read();
        assert!(!card.done(LiveProfileCard::state(&initial).unwrap()));

        // Dropping the variable's strong Live drops the Subscription and closes the REQ.
        drop(live);

        // The cursor wakes with Closed (Err) so Screen finishes the widget immediately.
        assert!(
            tokio::time::timeout(Duration::from_secs(2), crate::wait::any_changed(cursors))
                .await
                .expect("dropping live profile must wake Screen cursor")
                .is_err()
        );
        let after = view.read();
        assert!(card.done(LiveProfileCard::state(&after).unwrap()));

        // Relay receives CLOSE for the exact kind-0 REQ even while `view` is still held.
        let close = tokio::time::timeout(Duration::from_secs(2), relay.next_write())
            .await
            .expect("dropping live profile must send CLOSE to the relay")
            .finish();
        assert_eq!(
            close,
            ClientMessage::Close {
                subscription_id: request_id,
            }
        );
        drop(view);
    }
}
