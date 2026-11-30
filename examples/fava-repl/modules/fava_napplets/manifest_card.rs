//! Live widgets and detached colored cards for NIP-5D napplet manifests.

use std::any::Any;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, Weak};

use fava_live::Changes;
use fava_napplets::{NappletKind, NappletManifest};
use fava_nip19::Nip19;
use fava_primitives::{PublicKey, RelayUrl};
use fava_relay::ReqState;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget as _};
use unicode_width::UnicodeWidthChar;

use super::NappletManifestObject;
use crate::bindings::card::{
    AMBER, BAR, BG, BLUE, DIM, FG, GREEN, RED, Selection, age, badge, blank, bold, count, host,
    pad, row, short_id, styled,
};
use crate::bindings::objects::app;
use crate::query::Started;
use crate::render::Card;
use crate::value::{AppObject, Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

const CHIP_LABEL_MAX: usize = 22;
const SHOWN_LIST_ROWS: usize = 10;

pub(crate) fn manifest_summary_line(manifest: &NappletManifest) -> String {
    let label = manifest_label(manifest);
    format!(
        "{} · {} · {}",
        manifest.kind.as_u16(),
        label,
        short_id(&manifest.artifact_hash)
    )
}

fn manifest_label(manifest: &NappletManifest) -> String {
    match (&manifest.title, &manifest.identifier) {
        (Some(title), Some(id)) if title != id => format!("{title} ({id})"),
        (Some(title), _) => title.clone(),
        (None, Some(id)) => id.clone(),
        (None, None) => match manifest.kind {
            NappletKind::Snapshot => format!("snapshot {}", short_id(&manifest.id.to_hex())),
            NappletKind::Root => format!("root {}", short_npub(manifest.pubkey)),
            NappletKind::Named => short_id(&manifest.id.to_hex()),
        },
    }
}

fn chip_title(manifest: &NappletManifest) -> String {
    let raw = manifest
        .display_title()
        .map(str::to_owned)
        .unwrap_or_else(|| match manifest.kind {
            NappletKind::Snapshot => short_id(&manifest.id.to_hex()),
            NappletKind::Root => short_npub(manifest.pubkey),
            NappletKind::Named => short_id(&manifest.id.to_hex()),
        });
    truncate_columns(&sanitize_inline(&raw), CHIP_LABEL_MAX)
}

fn kind_badge(kind: NappletKind) -> (&'static str, Color) {
    match kind {
        NappletKind::Snapshot => ("snapshot 5129", AMBER),
        NappletKind::Root => ("root 15129", BLUE),
        NappletKind::Named => ("named 35129", GREEN),
    }
}

fn short_npub(key: PublicKey) -> String {
    let encoded = fava_nip19::encode(&Nip19::Npub(key)).expect("a public key encodes as npub");
    short_id(&encoded)
}

fn sanitize_inline(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|ch| {
            if matches!(ch, '\n' | '\r' | '\t') {
                ' '
            } else {
                ch
            }
        })
        .filter(|ch| !ch.is_control())
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_columns(text: &str, max_columns: usize) -> String {
    let total: usize = text.chars().map(|ch| ch.width().unwrap_or(0)).sum();
    if total <= max_columns {
        return text.to_owned();
    }
    let limit = max_columns.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let width = ch.width().unwrap_or(0);
        if used + width > limit {
            break;
        }
        out.push(ch);
        used += width;
    }
    out.push('…');
    out
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if (bytes as f64) < MIB {
        format!("{:.1} KiB", bytes as f64 / KIB)
    } else {
        format!("{:.1} MiB", bytes as f64 / MIB)
    }
}

fn format_duration(duration: std::time::Duration) -> String {
    let secs = duration.as_secs_f64();
    if (secs - secs.round()).abs() < 1e-6 {
        format!("{}s", duration.as_secs())
    } else {
        format!("{secs:.1}s")
    }
}

fn known_tag_name(name: &str) -> bool {
    matches!(
        name,
        "x" | "d"
            | "title"
            | "R"
            | "O"
            | "z"
            | "i"
            | "server"
            | "icon"
            | "screenshot"
            | "preview"
            | "source"
            | "source-commit"
            | "source-archive"
            | "a"
            | "A"
    )
}

fn extra_tag_count(manifest: &NappletManifest) -> usize {
    manifest
        .tags
        .iter()
        .filter(|tag| !known_tag_name(tag.kind()))
        .count()
}

/// Detached colored card when no manifest has arrived yet.
pub(crate) fn pending_napplet_card() -> Card {
    Card::new(Text::from(vec![
        Line::from(vec![
            badge("pending", AMBER),
            Span::raw("  "),
            bold("No manifest received yet", FG),
        ]),
        Line::from(styled(
            "Live subscription stays open on the status bar and updates when a manifest arrives.",
            DIM,
        )),
    ]))
}

/// Detached colored card showing all NIP-5D fields of one [`NappletManifest`].
pub(crate) fn napplet_card(manifest: &NappletManifest) -> Card {
    let (kind_word, kind_color) = kind_badge(manifest.kind);
    let title = manifest_label(manifest);
    let mut lines = vec![
        Line::from(vec![
            badge(kind_word, kind_color),
            Span::raw("  "),
            bold(sanitize_inline(&title), FG),
        ]),
        Line::from(vec![
            styled(format!("{}  ", pad("author", 11)), DIM),
            styled(short_npub(manifest.pubkey), FG),
            styled(format!("  event {}", short_id(&manifest.id.to_hex())), DIM),
            if manifest.created_at.as_secs() > 0 {
                styled(format!("  {}", age(manifest.created_at)), DIM)
            } else {
                Span::raw("")
            },
        ]),
    ];

    if let Some(coord) = manifest.coordinate() {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("coordinate", 11)), DIM),
            styled(coord.to_string(), BLUE),
        ]));
    }

    lines.push(Line::from(vec![
        styled(format!("{}  ", pad("artifact x", 11)), DIM),
        bold(manifest.artifact_hash.clone(), FG),
    ]));

    let desc = sanitize_inline(&manifest.description);
    if !desc.is_empty() {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("description", 11)), DIM),
            styled(desc, FG),
        ]));
    }

    if !manifest.required_capabilities.is_empty() {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("required R", 11)), DIM),
            bold(manifest.required_capabilities.join(", "), AMBER),
        ]));
    } else {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("required R", 11)), DIM),
            styled("none (pure sandbox)", GREEN),
        ]));
    }

    if !manifest.optional_capabilities.is_empty() {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("optional O", 11)), DIM),
            styled(manifest.optional_capabilities.join(", "), BLUE),
        ]));
    }

    if !manifest.archetypes.is_empty() {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("archetypes", 11)), DIM),
            styled(manifest.archetypes.join(", "), FG),
        ]));
    }

    if !manifest.intents.is_empty() {
        let eligible: BTreeSet<&str> = manifest
            .eligible_intents()
            .into_iter()
            .map(|intent| intent.identity.as_str())
            .collect();
        for (index, intent) in manifest.intents.iter().enumerate() {
            let label = if index == 0 {
                pad("intents", 11)
            } else {
                pad("", 11)
            };
            let mut spans = vec![
                styled(format!("{label}  "), DIM),
                styled(intent.identity.clone(), FG),
            ];
            if !intent.params.is_empty() {
                spans.push(styled(format!(" ({})", intent.params.join(", ")), DIM));
            }
            if eligible.contains(intent.identity.as_str()) {
                spans.push(styled("  eligible", GREEN));
            } else if intent.convention().is_none() {
                spans.push(styled("  custom (non-convention)", DIM));
            } else {
                spans.push(styled("  ineligible (unmatched z)", AMBER));
            }
            lines.push(Line::from(spans));
        }
    }

    if !manifest.servers.is_empty() {
        for (index, server) in manifest.servers.iter().enumerate() {
            let label = if index == 0 {
                pad("servers", 11)
            } else {
                pad("", 11)
            };
            lines.push(Line::from(vec![
                styled(format!("{label}  "), DIM),
                styled(server.clone(), BLUE),
            ]));
        }
    }

    if let Some(icon) = &manifest.icon {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("icon", 11)), DIM),
            styled(short_id(&icon.sha256), FG),
            styled(format!("  {} (.{})", icon.mime_type, icon.extension()), DIM),
        ]));
    }

    for (index, shot) in manifest.screenshots.iter().enumerate() {
        let label = if index == 0 {
            pad("screenshots", 11)
        } else {
            pad("", 11)
        };
        let mut parts = vec![short_id(&shot.sha256)];
        if let Some(mime) = &shot.mime_type {
            parts.push(mime.clone());
        }
        if let Some(dim) = shot.dimensions {
            parts.push(format!("{}x{}", dim.width, dim.height));
        }
        if let Some(size) = shot.size {
            parts.push(format_bytes(size));
        }
        let mut spans = vec![
            styled(format!("{label}  "), DIM),
            styled(parts.join(" · "), FG),
        ];
        if let Some(alt) = &shot.alt {
            spans.push(styled(format!("  “{}”", sanitize_inline(alt)), DIM));
        }
        lines.push(Line::from(spans));
    }

    if let Some(preview) = &manifest.preview {
        let mut parts = vec![short_id(&preview.sha256)];
        if let Some(mime) = &preview.mime_type {
            parts.push(mime.clone());
        }
        if let Some(dur) = preview.duration {
            parts.push(format_duration(dur));
        }
        if let Some(dim) = preview.dimensions {
            parts.push(format!("{}x{}", dim.width, dim.height));
        }
        if let Some(size) = preview.size {
            parts.push(format_bytes(size));
        }
        let mut spans = vec![
            styled(format!("{}  ", pad("preview", 11)), DIM),
            styled(parts.join(" · "), FG),
        ];
        if let Some(alt) = &preview.alt {
            spans.push(styled(format!("  “{}”", sanitize_inline(alt)), DIM));
        }
        lines.push(Line::from(spans));
    }

    if let Some(source) = &manifest.source {
        let mut spans = vec![
            styled(format!("{}  ", pad("source", 11)), DIM),
            styled(source.clone(), BLUE),
        ];
        if let Some(commit) = &manifest.source_commit {
            spans.push(styled(
                format!("  @{}", &commit[..commit.len().min(12)]),
                DIM,
            ));
        }
        lines.push(Line::from(spans));
    }

    if let Some(archive) = &manifest.source_archive {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("archive", 11)), DIM),
            styled(archive.url.clone(), BLUE),
            styled(
                format!("  {} · {}", archive.mime_type, short_id(&archive.sha256)),
                DIM,
            ),
        ]));
    }

    if let Some(parent) = &manifest.parent {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("parent a", 11)), DIM),
            styled(parent.to_string(), AMBER),
        ]));
    }

    if let Some(root) = &manifest.root {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("root A", 11)), DIM),
            styled(root.to_string(), AMBER),
        ]));
    }

    let extra = extra_tag_count(manifest);
    if extra > 0 {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("extra tags", 11)), DIM),
            styled(
                format!("{} preserved in manifest.tags", count(extra, "tag")),
                DIM,
            ),
        ]));
    }

    Card::new(Text::from(lines))
}

/// Detached colored capability compatibility card for a shell with `available` domains.
pub(crate) fn napplet_check_card(manifest: &NappletManifest, available: &[String]) -> Card {
    let available_set: BTreeSet<&str> = available.iter().map(String::as_str).collect();
    let missing = manifest.missing_capabilities(available);
    let compatible = missing.is_empty();
    let exposed = manifest.exposed_capabilities(available);
    let intent_handler = manifest.is_intent_handler_for(available);
    let title = manifest_label(manifest);

    let (status_word, status_color) = if compatible {
        ("compatible", GREEN)
    } else {
        ("missing capabilities", RED)
    };

    let mut lines = vec![
        Line::from(vec![
            badge(status_word, status_color),
            Span::raw("  "),
            bold(sanitize_inline(&title), FG),
        ]),
        Line::from(vec![
            styled(format!("{}  ", pad("shell caps", 11)), DIM),
            if available.is_empty() {
                styled("none", DIM)
            } else {
                styled(available.join(", "), FG)
            },
        ]),
    ];

    if manifest.required_capabilities.is_empty() {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("required R", 11)), DIM),
            styled("✓ none required", GREEN),
        ]));
    } else {
        for (index, domain) in manifest.required_capabilities.iter().enumerate() {
            let label = if index == 0 {
                pad("required R", 11)
            } else {
                pad("", 11)
            };
            let present = available_set.contains(domain.as_str());
            let (mark, note, color) = if present {
                ("✓", "supported", GREEN)
            } else {
                ("✕", "missing", RED)
            };
            lines.push(Line::from(vec![
                styled(format!("{label}  "), DIM),
                bold(mark, color),
                Span::raw(" "),
                styled(pad(domain, 16), FG),
                styled(note, color),
            ]));
        }
    }

    for (index, domain) in manifest.optional_capabilities.iter().enumerate() {
        let label = if index == 0 {
            pad("optional O", 11)
        } else {
            pad("", 11)
        };
        let present = available_set.contains(domain.as_str());
        let (mark, note, color) = if present {
            ("✓", "available", GREEN)
        } else {
            ("○", "optional, unavailable", DIM)
        };
        lines.push(Line::from(vec![
            styled(format!("{label}  "), DIM),
            bold(mark, color),
            Span::raw(" "),
            styled(pad(domain, 16), FG),
            styled(note, color),
        ]));
    }

    lines.push(Line::from(vec![
        styled(format!("{}  ", pad("exposed", 11)), DIM),
        if exposed.is_empty() {
            styled("none", DIM)
        } else {
            styled(exposed.join(", "), BLUE)
        },
    ]));

    let eligible_count = manifest.eligible_intents().len();
    let intent_line = if intent_handler {
        styled(
            format!("✓ yes ({})", count(eligible_count, "eligible intent")),
            GREEN,
        )
    } else if eligible_count == 0 {
        styled("○ no (no eligible intents)", DIM)
    } else {
        styled("○ no (requires compatible shell + intent capability)", DIM)
    };
    lines.push(Line::from(vec![
        styled(format!("{}  ", pad("intents", 11)), DIM),
        intent_line,
    ]));

    Card::new(Text::from(lines))
}

/// Detached colored catalog card for a list of manifests.
pub(crate) fn napplet_list_card(
    heading: &str,
    manifests: &[NappletManifest],
    available: Option<&[String]>,
) -> Card {
    let mut sorted: Vec<&NappletManifest> = manifests.iter().collect();
    sorted.sort_by(|a, b| {
        b.created_at.cmp(&a.created_at).then_with(|| {
            manifest_label(a)
                .to_lowercase()
                .cmp(&manifest_label(b).to_lowercase())
        })
    });

    let mut lines = vec![Line::raw(format!(
        "{heading} · {}",
        count(sorted.len(), "napplet")
    ))];

    if sorted.is_empty() {
        lines.push(Line::from(styled("No napplets discovered yet", DIM)));
    } else {
        for manifest in sorted {
            let (kind_short, kind_color) = match manifest.kind {
                NappletKind::Snapshot => ("5129", AMBER),
                NappletKind::Root => ("15129", BLUE),
                NappletKind::Named => ("35129", GREEN),
            };
            let mut spans = vec![
                bold(pad(kind_short, 5), kind_color),
                Span::raw("  "),
                bold(sanitize_inline(&manifest_label(manifest)), FG),
                styled(format!("  {}", short_id(&manifest.artifact_hash)), DIM),
            ];
            if let Some(caps) = available {
                if manifest.is_supported_by(caps) {
                    spans.push(styled("  ✓ compatible", GREEN));
                } else {
                    let missing = manifest.missing_capabilities(caps);
                    spans.push(styled(format!("  ✕ missing {}", missing.join(",")), RED));
                }
            }
            if !manifest.servers.is_empty() {
                spans.push(styled(
                    format!("  {}", count(manifest.servers.len(), "server")),
                    BLUE,
                ));
            }
            if manifest.created_at.as_secs() > 0 {
                spans.push(styled(format!("  {}", age(manifest.created_at)), DIM));
            }
            lines.push(Line::from(spans));
        }
    }

    Card::new(Text::from(lines))
}

/// Static widget registered on `NappletManifest`.
pub(crate) struct NappletManifestCard;

impl Widget for NappletManifestCard {
    type State = NappletManifestObject;

    fn state(value: &Value) -> Option<&Self::State> {
        let Value::Native(Native::App(object)) = value else {
            return None;
        };
        object.as_any().downcast_ref()
    }

    fn chip(&self, manifest: &NappletManifestObject, _pulse: Pulse) -> Vec<Span<'static>> {
        let (_, color) = kind_badge(manifest.0.kind);
        vec![
            bold("●", color),
            styled(format!(" {}", chip_title(&manifest.0)), FG),
        ]
    }

    fn height(&self, manifest: &NappletManifestObject, _tab: usize, width: u16) -> u16 {
        let card = napplet_card(&manifest.0);
        u16::try_from(card.lines(width).len()).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        manifest: &NappletManifestObject,
        _pulse: Pulse,
        _tab: usize,
        _focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let card = napplet_card(&manifest.0);
        Paragraph::new(Text::from(card.lines(area.width))).render(area, buffer);
    }

    fn rows(&self, _manifest: &NappletManifestObject, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![Action::new('x', "hide", format!("/hide {variable}"))],
        }]
    }

    fn done(&self, _manifest: &NappletManifestObject) -> bool {
        false
    }

    fn summary(&self, manifest: &NappletManifestObject) -> Vec<Span<'static>> {
        vec![Span::raw(manifest_summary_line(&manifest.0))]
    }
}

/// Live napplet widget wrapping an existing `ValueSubscription<NappletManifest>` without starting
/// a second query. Owns its own `Arc<Started>` so `drop($widget)` ends the status-bar card even
/// while the underlying `$sub` binding stays alive.
pub(crate) struct NappletWidgetObject {
    pub(crate) started: Arc<Started>,
}

impl AppObject for NappletWidgetObject {
    fn type_name(&self) -> &'static str {
        "NappletWidget"
    }

    fn is_clone(&self) -> bool {
        false
    }

    fn render(&self) -> serde_json::Value {
        let manifests = read_manifests(&self.started);
        serde_json::json!({
            "napplets": manifests.len(),
            "titles": manifests.iter().map(manifest_label).collect::<Vec<_>>(),
        })
    }

    fn watch(&self) -> Vec<Changes> {
        self.started.changes()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Clone)]
struct RelayLine {
    url: RelayUrl,
    state: ReqState,
    eose: bool,
}

#[derive(Clone, Default)]
struct LiveSnapshot {
    manifests: Vec<NappletManifest>,
    relays: Vec<RelayLine>,
}

impl LiveSnapshot {
    fn of(started: &Started) -> Self {
        let mut manifests = read_manifests(started);
        manifests.sort_by(|a, b| {
            b.created_at.cmp(&a.created_at).then_with(|| {
                manifest_label(a)
                    .to_lowercase()
                    .cmp(&manifest_label(b).to_lowercase())
            })
        });
        let relays = started
            .requests()
            .snapshot()
            .iter()
            .map(|request| {
                let progress = request.progress.snapshot();
                RelayLine {
                    url: request.relay.url().clone(),
                    state: progress.state.clone(),
                    eose: progress.eose,
                }
            })
            .collect();
        Self { manifests, relays }
    }

    fn caught_up(&self) -> bool {
        !self.relays.is_empty() && self.relays.iter().all(|line| line.eose)
    }
}

pub(crate) fn read_manifests(started: &Started) -> Vec<NappletManifest> {
    started
        .set_view()
        .live::<BTreeSet<NappletManifest>>()
        .map(|live| live.snapshot().iter().cloned().collect())
        .unwrap_or_default()
}

pub(crate) struct LiveFacts {
    started: Weak<Started>,
    last: Mutex<LiveSnapshot>,
}

impl LiveFacts {
    fn snapshot(&self) -> (LiveSnapshot, bool) {
        let mut last = self.last.lock().expect("napplet widget poisoned");
        match self.started.upgrade() {
            Some(started) => {
                *last = LiveSnapshot::of(&started);
                (last.clone(), false)
            }
            None => (last.clone(), true),
        }
    }
}

impl AppObject for LiveFacts {
    fn type_name(&self) -> &'static str {
        "NappletWidget"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::json!("NappletWidget")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(crate) struct LiveNappletCard;

impl LiveNappletCard {
    fn lines(
        snapshot: &LiveSnapshot,
        dropped: bool,
        focus: Option<usize>,
        width: usize,
    ) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let (word, colour) = if dropped {
            ("dropped", DIM)
        } else if snapshot.relays.is_empty() {
            ("no relay requests", DIM)
        } else if snapshot.caught_up() {
            ("eose received", GREEN)
        } else {
            ("resolving", AMBER)
        };

        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge(word, colour),
                Span::raw("  "),
                bold("Napplets", FG),
                styled(
                    format!("  {}", count(snapshot.relays.len(), "relay request")),
                    DIM,
                ),
            ],
            vec![
                styled(count(snapshot.manifests.len(), "napplet"), DIM),
                Span::raw(" "),
            ],
            width,
            selection.background(0, BAR),
        )];
        lines.push(blank(width));

        for line in &snapshot.relays {
            let (mark, state_word, state_color) = match &line.state {
                ReqState::Pending => ("◌", "pending", AMBER),
                ReqState::Active => ("●", "active", GREEN),
                ReqState::Closed(_) => ("✕", "closed", RED),
            };
            let mut left = vec![
                Span::raw("  "),
                styled(mark, state_color),
                Span::raw(" "),
                styled(pad(&host(&line.url), 28), FG),
                bold(pad(state_word, 9), state_color),
                if line.eose {
                    styled("EOSE ✓", GREEN)
                } else {
                    styled("no EOSE", DIM)
                },
            ];
            if let ReqState::Closed(message) = &line.state {
                left.push(styled(format!("  {message}"), RED));
            }
            lines.push(row(left, Vec::new(), width, BG));
        }

        if !snapshot.relays.is_empty() {
            lines.push(blank(width));
        }

        lines.push(row(vec![bold("  Manifests", FG)], Vec::new(), width, BG));
        if snapshot.manifests.is_empty() {
            lines.push(row(vec![styled("  none yet", DIM)], Vec::new(), width, BG));
        } else {
            for manifest in snapshot.manifests.iter().take(SHOWN_LIST_ROWS) {
                let (kind_short, kind_color) = match manifest.kind {
                    NappletKind::Snapshot => ("5129", AMBER),
                    NappletKind::Root => ("15129", BLUE),
                    NappletKind::Named => ("35129", GREEN),
                };
                let mut left = vec![
                    Span::raw("  "),
                    bold(pad(kind_short, 5), kind_color),
                    Span::raw("  "),
                    bold(sanitize_inline(&manifest_label(manifest)), FG),
                    styled(format!("  {}", short_id(&manifest.artifact_hash)), DIM),
                ];
                if !manifest.required_capabilities.is_empty() {
                    left.push(styled(
                        format!("  R:[{}]", manifest.required_capabilities.join(",")),
                        AMBER,
                    ));
                }
                let right = if manifest.created_at.as_secs() > 0 {
                    vec![styled(age(manifest.created_at), DIM), Span::raw(" ")]
                } else {
                    Vec::new()
                };
                lines.push(row(left, right, width, BG));
            }
            if snapshot.manifests.len() > SHOWN_LIST_ROWS {
                lines.push(row(
                    vec![styled(
                        format!(
                            "  … and {} more",
                            snapshot.manifests.len() - SHOWN_LIST_ROWS
                        ),
                        DIM,
                    )],
                    Vec::new(),
                    width,
                    BG,
                ));
            }
        }
        lines.push(blank(width));
        lines
    }
}

impl Widget for LiveNappletCard {
    type State = LiveFacts;

    fn state(value: &Value) -> Option<&Self::State> {
        let Value::Native(Native::App(object)) = value else {
            return None;
        };
        object.as_any().downcast_ref()
    }

    fn kept(&self, value: &Value) -> Option<Value> {
        let Value::Native(Native::App(object)) = value else {
            return None;
        };
        let widget = object.as_any().downcast_ref::<NappletWidgetObject>()?;
        Some(app(LiveFacts {
            started: Arc::downgrade(&widget.started),
            last: Mutex::new(LiveSnapshot::of(&widget.started)),
        }))
    }

    fn chip(&self, facts: &LiveFacts, pulse: Pulse) -> Vec<Span<'static>> {
        let (snapshot, _) = facts.snapshot();
        let (glyph, colour) = if snapshot.relays.is_empty() {
            ('○', DIM)
        } else if snapshot.caught_up() {
            ('●', GREEN)
        } else {
            let turn = usize::try_from(pulse.elapsed().as_millis() / 250).unwrap_or(0);
            (['◐', '◓', '◑', '◒'][turn % 4], AMBER)
        };
        let label = match snapshot.manifests.as_slice() {
            [] => " 0 napplets".to_owned(),
            [only] => format!(" {}", chip_title(only)),
            many => format!(" {}", count(many.len(), "napplet")),
        };
        vec![bold(glyph.to_string(), colour), styled(label, FG)]
    }

    fn ends_when_dropped(&self) -> bool {
        true
    }

    fn height(&self, facts: &LiveFacts, _tab: usize, width: u16) -> u16 {
        let (snapshot, dropped) = facts.snapshot();
        let lines = Self::lines(&snapshot, dropped, None, usize::from(width)).len();
        u16::try_from(lines).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        facts: &LiveFacts,
        _pulse: Pulse,
        _tab: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let (snapshot, dropped) = facts.snapshot();
        Paragraph::new(Self::lines(
            &snapshot,
            dropped,
            focus,
            usize::from(area.width),
        ))
        .render(area, buffer);
    }

    fn rows(&self, _facts: &LiveFacts, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![
                Action::new('c', "close REQs", format!("{variable}.close()")),
                Action::new('s', "stop", format!("{variable}.stop()")),
                Action::new('d', "drop", format!("drop({variable})")),
                Action::new('x', "hide", format!("/hide {variable}")),
            ],
        }]
    }

    fn done(&self, facts: &LiveFacts) -> bool {
        facts.started.upgrade().is_none()
    }

    fn summary(&self, facts: &LiveFacts) -> Vec<Span<'static>> {
        let (snapshot, dropped) = facts.snapshot();
        let prefix = if dropped { "dropped, " } else { "" };
        vec![Span::raw(format!(
            "{prefix}{}, {}",
            count(snapshot.manifests.len(), "napplet"),
            count(snapshot.relays.len(), "relay request"),
        ))]
    }

    fn changes(&self, facts: &LiveFacts) -> Vec<Changes> {
        let Some(started) = facts.started.upgrade() else {
            return Vec::new();
        };
        let mut changes = started.changes();
        let requests = started.requests();
        changes.push(requests.changes());
        for request in requests.snapshot().iter() {
            changes.push(request.progress.changes());
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use fava_event_builder::{Draft, EventBuilder};
    use fava_napplets::{KIND_NAPPLET_NAMED, KIND_NAPPLET_SNAPSHOT};
    use fava_primitives::{Coordinate, Tag, Timestamp};
    use fava_test_support::TestAccount;

    use super::*;

    const HASH_A: &str = "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99";
    const HASH_B: &str = "ae7a3bd1a3fa9d824d0e64a6f57fe6cb4dd80c423786b6a2ecb94d587c94c75a";
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn sample_named() -> NappletManifest {
        let author = TestAccount::new("card-author").public_key();
        let event = EventBuilder::new()
            .kind(KIND_NAPPLET_NAMED)
            .created_at(Timestamp::from_secs(1_700_000_000))
            .set_content("A collaborative notes workspace")
            .tag(Tag::identifier("notes"))
            .tag(Tag::custom("x", [HASH_A]))
            .tag(Tag::custom("title", ["Notes Studio"]))
            .tag(Tag::custom("R", ["relay"]))
            .tag(Tag::custom("R", ["signer"]))
            .tag(Tag::custom("O", ["theme"]))
            .tag(Tag::custom("O", ["intent"]))
            .tag(Tag::custom("z", ["notes"]))
            .tag(Tag::custom("i", ["napplet:notes/open", "id"]))
            .tag(Tag::custom("server", ["https://blossom.example.com"]))
            .tag(Tag::custom("icon", [HASH_B, "image/png"]))
            .tag(Tag::custom(
                "screenshot",
                [
                    &format!("x {HASH_B}"),
                    "m image/png",
                    "dim 1280x720",
                    "size 20480",
                    "alt Main editor",
                ],
            ))
            .tag(Tag::custom(
                "preview",
                [&format!("x {HASH_B}"), "m video/webm", "duration 6.5"],
            ))
            .tag(Tag::custom(
                "source",
                ["https://git.example.com/org/notes.git"],
            ))
            .tag(Tag::custom("source-commit", [COMMIT]))
            .tag(Tag::custom(
                "source-archive",
                [
                    "https://releases.example.com/notes.tar.gz",
                    HASH_B,
                    "application/gzip",
                ],
            ))
            .tag(Tag::custom("x-custom-meta", ["preserved"]))
            .finalize(author)
            .unwrap();
        NappletManifest::from_event(&event).unwrap()
    }

    #[test]
    fn napplet_card_formats_all_fields_with_colors_and_no_json() {
        let manifest = sample_named();
        let card = napplet_card(&manifest);
        let plain = card.plain();

        for expected in [
            "NAMED 35129",
            "Notes Studio (notes)",
            HASH_A,
            "A collaborative notes workspace",
            "relay, signer",
            "theme, intent",
            "napplet:notes/open (id)",
            "eligible",
            "https://blossom.example.com",
            "image/png (.png)",
            "1280x720",
            "Main editor",
            "video/webm",
            "6.5s",
            "https://git.example.com/org/notes.git",
            "@0123456789ab",
            "https://releases.example.com/notes.tar.gz",
            "1 tag preserved in manifest.tags",
        ] {
            assert!(
                plain.contains(expected),
                "missing {expected:?} in:\n{plain}"
            );
        }
        assert!(!plain.contains("{\""), "unexpected JSON in:\n{plain}");

        let lines = card.lines(120);
        assert!(
            lines
                .iter()
                .flat_map(|line| &line.spans)
                .any(|span| span.content.contains("https://blossom.example.com")
                    && span.style.fg == Some(BLUE))
        );
    }

    #[test]
    fn napplet_card_shows_snapshot_lineage() {
        let author = TestAccount::new("snap-card").public_key();
        let parent = Coordinate::new(KIND_NAPPLET_NAMED, author).identifier("notes");
        let root = Coordinate::new(15129, author);
        let event = EventBuilder::new()
            .kind(KIND_NAPPLET_SNAPSHOT)
            .created_at(Timestamp::from_secs(1_700_000_000))
            .tag(Tag::custom("x", [HASH_A]))
            .tag(Tag::custom("a", [parent.to_string()]))
            .tag(Tag::custom("A", [root.to_string()]))
            .finalize(author)
            .unwrap();
        let manifest = NappletManifest::from_event(&event).unwrap();
        let plain = napplet_card(&manifest).plain();
        assert!(plain.contains("SNAPSHOT 5129"), "{plain}");
        assert!(plain.contains(&parent.to_string()), "{plain}");
        assert!(plain.contains(&root.to_string()), "{plain}");
    }

    #[test]
    fn napplet_check_card_reports_missing_and_compatible_states() {
        let manifest = sample_named();

        let missing_card = napplet_check_card(&manifest, &["relay".into(), "theme".into()]);
        let plain = missing_card.plain();
        assert!(plain.contains("MISSING CAPABILITIES"), "{plain}");
        assert!(plain.contains("✓ relay"), "{plain}");
        assert!(plain.contains("✕ signer"), "{plain}");
        assert!(plain.contains("✓ theme"), "{plain}");
        assert!(plain.contains("○ intent"), "{plain}");
        assert!(plain.contains("relay, theme"), "{plain}");

        let ok_card = napplet_check_card(
            &manifest,
            &["relay".into(), "signer".into(), "intent".into()],
        );
        let plain = ok_card.plain();
        assert!(plain.contains("COMPATIBLE"), "{plain}");
        assert!(plain.contains("✓ yes (1 eligible intent)"), "{plain}");
    }

    #[test]
    fn napplet_list_card_handles_empty_and_populated_catalogs() {
        let empty = napplet_list_card("Catalog", &[], None).plain();
        assert!(empty.contains("Catalog · 0 napplets"), "{empty}");
        assert!(empty.contains("No napplets discovered yet"), "{empty}");

        let manifest = sample_named();
        let populated = napplet_list_card("Catalog", &[manifest], Some(&["relay".into()])).plain();
        assert!(populated.contains("Catalog · 1 napplet"), "{populated}");
        assert!(populated.contains("35129"), "{populated}");
        assert!(populated.contains("Notes Studio (notes)"), "{populated}");
        assert!(populated.contains("✕ missing signer"), "{populated}");
    }

    #[test]
    fn napplet_card_distinguishes_custom_and_unmatched_intents() {
        let author = TestAccount::new("intent-labels").public_key();
        let event = EventBuilder::new()
            .kind(KIND_NAPPLET_NAMED)
            .created_at(Timestamp::from_secs(1_700_000_000))
            .tag(Tag::identifier("notes"))
            .tag(Tag::custom("x", [HASH_A]))
            .tag(Tag::custom("z", ["notes"]))
            .tag(Tag::custom("i", ["napplet:notes/open"]))
            .tag(Tag::custom("i", ["napplet:calendar/open"]))
            .tag(Tag::custom("i", ["custom:notes/open"]))
            .finalize(author)
            .unwrap();
        let manifest = NappletManifest::from_event(&event).unwrap();
        let plain = napplet_card(&manifest).plain();
        assert!(plain.contains("napplet:notes/open  eligible"), "{plain}");
        assert!(
            plain.contains("napplet:calendar/open  ineligible (unmatched z)"),
            "{plain}"
        );
        assert!(
            plain.contains("custom:notes/open  custom (non-convention)"),
            "{plain}"
        );
    }

    #[tokio::test]
    async fn live_napplet_card_ends_on_widget_drop_even_while_started_lives() {
        let query = crate::query::Query::new(
            fava::LiveQuery::<NappletManifest>::empty(),
            |m| app(NappletManifestObject(m.clone())),
            |_| Err("expected NappletManifest".to_owned()),
        );
        let started = query.start();
        let widget_val = app(NappletWidgetObject {
            started: Arc::new(started.clone()),
        });
        let kept = LiveNappletCard.kept(&widget_val).unwrap();
        let facts = LiveNappletCard::state(&kept).unwrap();
        assert!(!LiveNappletCard.done(facts));

        // Dropping the widget alone must end the card immediately even while `started` is kept.
        drop(widget_val);
        assert!(LiveNappletCard.done(facts));
        drop(started);
    }
}
