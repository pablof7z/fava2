use std::collections::BTreeSet;
use std::time::Duration;

use fava::snapshot;
use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{Coordinate, Event, EventId, KIND_TEXT_NOTE, PublicKey, Tag, Timestamp};
use fava_test_support::TestAccount;

use super::*;

const HASH_A: &str = "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99";
const HASH_B: &str = "ae7a3bd1a3fa9d824d0e64a6f57fe6cb4dd80c423786b6a2ecb94d587c94c75a";
const HASH_C: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const COMMIT_40: &str = "0123456789abcdef0123456789abcdef01234567";
const COMMIT_64: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn author() -> PublicKey {
    TestAccount::new("napplet-author").public_key()
}

fn other_author() -> PublicKey {
    TestAccount::new("napplet-other").public_key()
}

fn row(values: &[&str]) -> Tag {
    Tag::parse(values.iter().map(|value| (*value).to_owned())).unwrap()
}

fn build_event(kind: u16, content: &str, tags: impl IntoIterator<Item = Tag>) -> Event {
    EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(1_700_000_000))
        .set_content(content)
        .add_tags(tags)
        .finalize(author())
        .unwrap()
}

#[test]
fn canonical_5d_named_example_decodes_all_fields() {
    let tags = vec![
        Tag::identifier("my-napplet"),
        row(&["x", HASH_A]),
        row(&["z", "feed"]),
        row(&["i", "napplet:feed/open"]),
        row(&["i", "napplet:feed/edit", "filters", "relays"]),
        row(&["R", "relay"]),
        row(&["O", "theme"]),
        row(&["icon", HASH_B, "image/png"]),
        row(&["server", "https://blossom.example.com"]),
        row(&["title", "My Napplet"]),
        row(&["source", "https://github.com/example/my-napplet"]),
    ];
    let event = build_event(
        KIND_NAPPLET_NAMED,
        "A feed viewer and editor hosted on Nostr",
        tags.clone(),
    );

    let manifest = NappletManifest::from_event(&event).unwrap();
    assert_eq!(manifest.id, event.id);
    assert_eq!(manifest.pubkey, author());
    assert_eq!(manifest.created_at, Timestamp::from_secs(1_700_000_000));
    assert_eq!(manifest.kind, NappletKind::Named);
    assert_eq!(manifest.identifier.as_deref(), Some("my-napplet"));
    assert_eq!(manifest.d_tag(), "my-napplet");
    assert_eq!(
        manifest.reference(),
        NappletRef::named(author(), "my-napplet").unwrap()
    );
    assert_eq!(
        manifest.coordinate(),
        Some(Coordinate::new(KIND_NAPPLET_NAMED, author()).identifier("my-napplet"))
    );
    assert_eq!(manifest.artifact_hash, HASH_A);
    assert_eq!(manifest.title.as_deref(), Some("My Napplet"));
    assert_eq!(
        manifest.description,
        "A feed viewer and editor hosted on Nostr"
    );
    assert_eq!(manifest.required_capabilities, vec!["relay"]);
    assert_eq!(manifest.optional_capabilities, vec!["theme"]);
    assert_eq!(manifest.archetypes, vec!["feed"]);
    assert_eq!(
        manifest.intents,
        vec![
            NappletIntent {
                identity: "napplet:feed/open".to_owned(),
                params: vec![],
            },
            NappletIntent {
                identity: "napplet:feed/edit".to_owned(),
                params: vec!["filters".to_owned(), "relays".to_owned()],
            },
        ]
    );
    assert_eq!(manifest.servers, vec!["https://blossom.example.com"]);
    assert_eq!(
        manifest.icon,
        Some(NappletIcon {
            sha256: HASH_B.to_owned(),
            mime_type: "image/png".to_owned(),
        })
    );
    assert!(manifest.screenshots.is_empty());
    assert!(manifest.preview.is_none());
    assert_eq!(
        manifest.source.as_deref(),
        Some("https://github.com/example/my-napplet")
    );
    assert!(manifest.source_commit.is_none());
    assert!(manifest.source_archive.is_none());
    assert!(manifest.parent.is_none());
    assert!(manifest.root.is_none());
    assert_eq!(manifest.tags, tags);
}

#[test]
fn snapshot_and_root_kinds_decode_reference_and_coordinate() {
    let snap_event = build_event(
        KIND_NAPPLET_SNAPSHOT,
        "Pinned release",
        [row(&["x", HASH_A])],
    );
    let snap = NappletManifest::from_event(&snap_event).unwrap();
    assert_eq!(snap.kind, NappletKind::Snapshot);
    assert_eq!(snap.identifier, None);
    assert_eq!(snap.d_tag(), "");
    assert_eq!(snap.reference(), NappletRef::snapshot(snap_event.id));
    assert_eq!(snap.coordinate(), None);

    let root_event = build_event(KIND_NAPPLET_ROOT, "Author root", [row(&["x", HASH_B])]);
    let root = NappletManifest::from_event(&root_event).unwrap();
    assert_eq!(root.kind, NappletKind::Root);
    assert_eq!(root.identifier, None);
    assert_eq!(root.d_tag(), "");
    assert_eq!(root.reference(), NappletRef::root(author()));
    assert_eq!(
        root.coordinate(),
        Some(Coordinate::new(KIND_NAPPLET_ROOT, author()))
    );
}

#[test]
fn kinds_references_coordinates_and_filters_match_nip_5d() {
    assert_eq!(NappletKind::try_from(5129), Ok(NappletKind::Snapshot));
    assert_eq!(NappletKind::try_from(15129), Ok(NappletKind::Root));
    assert_eq!(NappletKind::try_from(35129), Ok(NappletKind::Named));
    assert_eq!(NappletKind::Snapshot.as_u16(), 5129);
    assert_eq!(NappletKind::Root.as_u16(), 15129);
    assert_eq!(NappletKind::Named.as_u16(), 35129);
    for invalid in [0u16, 1, 30023, 35128, 35130] {
        assert!(NappletKind::try_from(invalid).is_err());
    }

    let key = author();
    let event_id = EventId::from_byte_array([7; 32]);
    let snap_ref = NappletRef::snapshot(event_id);
    let root_ref = NappletRef::root(key);
    let named_ref = NappletRef::named(key, "calendar").unwrap();
    assert!(NappletRef::named(key, "").is_err());

    assert_eq!(snap_ref.kind(), NappletKind::Snapshot);
    assert_eq!(root_ref.kind(), NappletKind::Root);
    assert_eq!(named_ref.kind(), NappletKind::Named);

    let root_coord = Coordinate::new(KIND_NAPPLET_ROOT, key);
    assert_eq!(NappletRef::try_from(root_coord), Ok(root_ref.clone()));
    let bad_root_coord = Coordinate::new(KIND_NAPPLET_ROOT, key).identifier("extra");
    assert!(NappletRef::try_from(bad_root_coord).is_err());

    let named_coord = Coordinate::new(KIND_NAPPLET_NAMED, key).identifier("calendar");
    assert_eq!(NappletRef::try_from(named_coord), Ok(named_ref.clone()));
    let empty_named_coord = Coordinate::new(KIND_NAPPLET_NAMED, key);
    assert!(NappletRef::try_from(empty_named_coord).is_err());

    let snap_coord = Coordinate::new(KIND_NAPPLET_SNAPSHOT, key);
    assert!(NappletRef::try_from(snap_coord).is_err());
    let article_coord = Coordinate::new(30023, key).identifier("post");
    assert!(NappletRef::try_from(article_coord).is_err());

    let snap_filter = snapshot(&snap_ref.filter());
    assert_eq!(snap_filter.kinds, Some(BTreeSet::from([5129])));
    assert_eq!(snap_filter.ids, Some(BTreeSet::from([event_id])));
    assert_eq!(snap_filter.authors, None);

    let root_filter = snapshot(&root_ref.filter());
    assert_eq!(root_filter.kinds, Some(BTreeSet::from([15129])));
    assert_eq!(root_filter.authors, Some(BTreeSet::from([key])));

    let named_filter = snapshot(&named_ref.filter());
    assert_eq!(named_filter.kinds, Some(BTreeSet::from([35129])));
    assert_eq!(named_filter.authors, Some(BTreeSet::from([key])));
    assert_eq!(
        named_filter
            .generic_tags
            .get(&fava_primitives::SingleLetterTag::LOWERCASE_D),
        Some(&BTreeSet::from(["calendar".to_owned()]))
    );

    let all_filter = snapshot(&manifest_filter());
    assert_eq!(all_filter.kinds, Some(BTreeSet::from([5129, 15129, 35129])));
}

#[test]
fn rejects_wrong_kinds_and_invalid_x_or_d_tags() {
    for wrong_kind in [KIND_TEXT_NOTE, 30023, 35130] {
        let event = build_event(wrong_kind, "desc", [row(&["x", HASH_A])]);
        assert!(NappletManifest::from_event(&event).is_err());
    }

    // Missing x
    assert!(NappletManifest::from_event(&build_event(KIND_NAPPLET_ROOT, "desc", [])).is_err());
    // Duplicate x (even identical)
    assert!(
        NappletManifest::from_event(&build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [row(&["x", HASH_A]), row(&["x", HASH_A])],
        ))
        .is_err()
    );
    // Uppercase, short, long, non-hex, bare x
    for bad_x in [
        row(&["x"]),
        row(&["x", &HASH_A.to_uppercase()]),
        row(&["x", &HASH_A[..63]]),
        row(&["x", &format!("{HASH_A}0")]),
        row(&["x", &format!("{}g", &HASH_A[..63])]),
    ] {
        assert!(
            NappletManifest::from_event(&build_event(KIND_NAPPLET_ROOT, "desc", [bad_x])).is_err()
        );
    }

    // Named (35129): missing d, empty d, bare d, duplicate d
    for bad_d_tags in [
        vec![row(&["x", HASH_A])],
        vec![row(&["x", HASH_A]), row(&["d"])],
        vec![row(&["x", HASH_A]), row(&["d", ""])],
        vec![
            row(&["x", HASH_A]),
            Tag::identifier("one"),
            Tag::identifier("two"),
        ],
    ] {
        assert!(
            NappletManifest::from_event(&build_event(KIND_NAPPLET_NAMED, "desc", bad_d_tags))
                .is_err()
        );
    }

    // Snapshot (5129) and Root (15129): any d tag (even empty) rejected
    for kind in [KIND_NAPPLET_SNAPSHOT, KIND_NAPPLET_ROOT] {
        for d_tag in [Tag::identifier("unexpected"), row(&["d", ""]), row(&["d"])] {
            let event = build_event(kind, "desc", [row(&["x", HASH_A]), d_tag]);
            assert!(NappletManifest::from_event(&event).is_err());
        }
    }
}

#[test]
fn under_validation_accepts_empty_content_unknown_domains_and_extra_tags() {
    let custom_tag = row(&["future-draft-tag", "alpha", "beta"]);
    let event = build_event(
        KIND_NAPPLET_ROOT,
        "",
        [
            row(&["x", HASH_A]),
            row(&["R", "relay"]),
            row(&["R", "future-nap-domain"]),
            row(&["R", "relay"]), // duplicate deduplicated
            row(&["R"]),          // bare skipped
            row(&["O", "custom-theme"]),
            row(&["O", "custom-theme"]),
            row(&["z", "calendar"]),
            row(&["z", "custom-archetype"]),
            row(&["z", "calendar"]),
            row(&["i", "custom:calendar/open", "date", "view"]),
            row(&["i", "invalid?query=1"]),
            row(&["i", "has space"]),
            row(&["i", "ok:intent", "bad param"]),
            row(&["i", "ok:intent", ""]),
            row(&["i"]),
            row(&["server", "https://blossom1.example"]),
            row(&["server", "https://blossom2.example"]),
            row(&["server", "https://blossom1.example"]),
            custom_tag.clone(),
        ],
    );

    let manifest = NappletManifest::from_event(&event).unwrap();
    assert_eq!(manifest.description, "");
    assert_eq!(
        manifest.required_capabilities,
        vec!["relay", "future-nap-domain"]
    );
    assert_eq!(manifest.optional_capabilities, vec!["custom-theme"]);
    assert_eq!(manifest.archetypes, vec!["calendar", "custom-archetype"]);
    assert_eq!(
        manifest.intents,
        vec![NappletIntent {
            identity: "custom:calendar/open".to_owned(),
            params: vec!["date".to_owned(), "view".to_owned()],
        }]
    );
    assert_eq!(
        manifest.servers,
        vec!["https://blossom1.example", "https://blossom2.example"]
    );
    assert!(manifest.tags.contains(&custom_tag));
}

#[test]
fn capability_compatibility_checks_r_subset_and_ignores_missing_o() {
    let event = build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["R", "relay"]),
            row(&["R", "storage"]),
            row(&["R", "relay"]),
            row(&["O", "theme"]),
            row(&["O", "payments"]),
        ],
    );
    let manifest = NappletManifest::from_event(&event).unwrap();

    assert!(manifest.is_supported_by(["relay", "storage"]));
    assert!(manifest.is_supported_by(["relay", "storage", "theme"]));
    assert!(
        manifest
            .missing_capabilities(["relay", "storage"])
            .is_empty()
    );

    assert!(!manifest.is_supported_by(["relay", "theme"]));
    assert_eq!(
        manifest.missing_capabilities(["relay", "theme"]),
        vec!["storage"]
    );
    assert_eq!(
        manifest.missing_capabilities::<&str>([]),
        vec!["relay", "storage"]
    );

    let zero_req = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [row(&["x", HASH_A]), row(&["O", "theme"])],
    ))
    .unwrap();
    assert!(zero_req.is_supported_by::<&str>([]));
    assert!(zero_req.missing_capabilities::<&str>([]).is_empty());
}

#[test]
fn icon_parsing_accepts_supported_formats_and_ignores_invalid_or_repeated() {
    for mime in ["image/png", "image/jpeg", "image/webp"] {
        let event = build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [row(&["x", HASH_A]), row(&["icon", HASH_B, mime])],
        );
        let manifest = NappletManifest::from_event(&event).unwrap();
        assert_eq!(
            manifest.icon,
            Some(NappletIcon {
                sha256: HASH_B.to_owned(),
                mime_type: mime.to_owned(),
            })
        );
    }

    // SVG, unsupported MIME, uppercase hash, bad length, wrong arity, repeated icon -> None (manifest still valid)
    for invalid_tags in [
        vec![row(&["x", HASH_A]), row(&["icon", HASH_B, "image/svg+xml"])],
        vec![row(&["x", HASH_A]), row(&["icon", HASH_B, "image/gif"])],
        vec![
            row(&["x", HASH_A]),
            row(&["icon", &HASH_B.to_uppercase(), "image/png"]),
        ],
        vec![row(&["x", HASH_A]), row(&["icon", "short", "image/png"])],
        vec![row(&["x", HASH_A]), row(&["icon", HASH_B])],
        vec![
            row(&["x", HASH_A]),
            row(&["icon", HASH_B, "image/png", "extra"]),
        ],
        vec![
            row(&["x", HASH_A]),
            row(&["icon", HASH_B, "image/png"]),
            row(&["icon", HASH_C, "image/webp"]),
        ],
    ] {
        let manifest =
            NappletManifest::from_event(&build_event(KIND_NAPPLET_ROOT, "desc", invalid_tags))
                .unwrap();
        assert_eq!(manifest.icon, None);
    }
}

#[test]
fn presentation_media_parses_nip92_screenshots_and_preview_with_ignore_rules() {
    let event = build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            // Valid screenshot 1 (fields out of order, spaces in alt, unknown optional field, duration ignored on screenshot)
            row(&[
                "screenshot",
                "alt The puzzle board with spaces",
                "dim 1200x750",
                "m image/png",
                &format!("x {HASH_B}"),
                "size 184320",
                "duration 5.0",
                "unknown foo",
            ]),
            // Invalid screenshot: missing x -> skipped
            row(&["screenshot", "m image/png", "dim 100x100"]),
            // Invalid screenshot: duplicate x -> skipped
            row(&[
                "screenshot",
                &format!("x {HASH_B}"),
                &format!("x {HASH_C}"),
                "m image/png",
            ]),
            // Invalid screenshot: unsupported SVG MIME -> skipped
            row(&["screenshot", &format!("x {HASH_C}"), "m image/svg+xml"]),
            // Valid screenshot 2 with malformed/repeated optional fields -> entry survives, bad fields dropped
            row(&[
                "screenshot",
                &format!("x {HASH_C}"),
                "dim 0x100",
                "size -5",
                "m image/jpeg",
                "m image/webp",
                "alt   ",
            ]),
            // Valid preview video
            row(&[
                "preview",
                &format!("x {HASH_B}"),
                "m video/webm",
                "dim 960x600",
                "duration 8.5",
                "size 512000",
                "alt Building a bridge",
            ]),
        ],
    );

    let manifest = NappletManifest::from_event(&event).unwrap();
    assert_eq!(
        manifest.screenshots,
        vec![
            NappletMedia {
                sha256: HASH_B.to_owned(),
                mime_type: Some("image/png".to_owned()),
                dimensions: Some(NappletDimensions {
                    width: 1200,
                    height: 750,
                }),
                size: Some(184_320),
                duration: None,
                alt: Some("The puzzle board with spaces".to_owned()),
            },
            NappletMedia {
                sha256: HASH_C.to_owned(),
                mime_type: None,
                dimensions: None,
                size: None,
                duration: None,
                alt: None,
            },
        ]
    );
    assert_eq!(
        manifest.preview,
        Some(NappletMedia {
            sha256: HASH_B.to_owned(),
            mime_type: Some("video/webm".to_owned()),
            dimensions: Some(NappletDimensions {
                width: 960,
                height: 600,
            }),
            size: Some(512_000),
            duration: Some(Duration::from_millis(8_500)),
            alt: Some("Building a bridge".to_owned()),
        })
    );

    // Preview with mp4 + integer duration
    let mp4_preview = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&[
                "preview",
                &format!("x {HASH_C}"),
                "m video/mp4",
                "duration 12",
            ]),
        ],
    ))
    .unwrap();
    assert_eq!(
        mp4_preview.preview.as_ref().and_then(|p| p.duration),
        Some(Duration::from_secs(12))
    );
    assert_eq!(
        mp4_preview
            .preview
            .as_ref()
            .and_then(|p| p.mime_type.as_deref()),
        Some("video/mp4")
    );

    // Multiple preview tags -> preview ignored (None), manifest still valid
    let dup_preview = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["preview", &format!("x {HASH_B}"), "m video/webm"]),
            row(&["preview", &format!("x {HASH_C}"), "m video/mp4"]),
        ],
    ))
    .unwrap();
    assert_eq!(dup_preview.preview, None);

    // Non-video preview MIME -> ignored
    let image_preview = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["preview", &format!("x {HASH_B}"), "m image/png"]),
        ],
    ))
    .unwrap();
    assert_eq!(image_preview.preview, None);
}

#[test]
fn source_metadata_validates_locations_commits_and_archives() {
    for valid_source in [
        "https://git.example.com/owner/napplet.git",
        "http://git.example.com/owner/napplet.git",
        "ssh://git@git.example.com/owner/napplet.git",
        "git://git.example.com/owner/napplet.git",
        "nostr://naddr1qqexample",
        "git@git.example.com:owner/napplet.git",
        "git.example.com:owner/napplet.git",
    ] {
        let event = build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [
                row(&["x", HASH_A]),
                row(&["source", valid_source]),
                row(&["source-commit", COMMIT_40]),
            ],
        );
        let manifest = NappletManifest::from_event(&event).unwrap();
        assert_eq!(manifest.source.as_deref(), Some(valid_source));
        assert_eq!(manifest.source_commit.as_deref(), Some(COMMIT_40));
    }

    // 64-char SHA-256 commit ID + valid source-archive
    let full = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["source", "https://git.example.com/owner/napplet.git"]),
            row(&["source-commit", COMMIT_64]),
            row(&[
                "source-archive",
                "https://releases.example.com/napplet-1.0.tar.gz",
                HASH_C,
                "application/gzip",
            ]),
        ],
    ))
    .unwrap();
    assert_eq!(full.source_commit.as_deref(), Some(COMMIT_64));
    assert_eq!(
        full.source_archive,
        Some(NappletSourceArchive {
            url: "https://releases.example.com/napplet-1.0.tar.gz".to_owned(),
            sha256: HASH_C.to_owned(),
            mime_type: "application/gzip".to_owned(),
        })
    );

    // Rejected source locations -> source is None AND source-commit is ignored
    for bad_source in [
        "file:///tmp/napplet",
        "/tmp/napplet",
        "./napplet",
        "C:\\Users\\dev\\napplet",
        "javascript:alert(1)",
        "nostr://",
        "https://example.com/has space",
    ] {
        let manifest = NappletManifest::from_event(&build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [
                row(&["x", HASH_A]),
                row(&["source", bad_source]),
                row(&["source-commit", COMMIT_40]),
            ],
        ))
        .unwrap();
        assert_eq!(manifest.source, None, "expected {bad_source} to be ignored");
        assert_eq!(manifest.source_commit, None);
    }

    // Repeated source or extra element -> ignored along with commit
    let repeated_source = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["source", "https://git.example.com/a"]),
            row(&["source", "https://git.example.com/b"]),
            row(&["source-commit", COMMIT_40]),
        ],
    ))
    .unwrap();
    assert_eq!(repeated_source.source, None);
    assert_eq!(repeated_source.source_commit, None);

    // Orphan source-commit without source -> ignored
    let orphan_commit = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [row(&["x", HASH_A]), row(&["source-commit", COMMIT_40])],
    ))
    .unwrap();
    assert_eq!(orphan_commit.source_commit, None);

    // Bad source-commit (uppercase, wrong len, repeated) -> ignored while source survives
    for bad_commit_tags in [
        vec![row(&["source-commit", &COMMIT_40.to_uppercase()])],
        vec![row(&["source-commit", "deadbeef"])],
        vec![
            row(&["source-commit", COMMIT_40]),
            row(&["source-commit", COMMIT_64]),
        ],
    ] {
        let mut tags = vec![
            row(&["x", HASH_A]),
            row(&["source", "https://git.example.com/a"]),
        ];
        tags.extend(bad_commit_tags);
        let manifest =
            NappletManifest::from_event(&build_event(KIND_NAPPLET_ROOT, "desc", tags)).unwrap();
        assert_eq!(
            manifest.source.as_deref(),
            Some("https://git.example.com/a")
        );
        assert_eq!(manifest.source_commit, None);
    }

    // Bad source-archive cases -> None without rejecting manifest
    for bad_archive in [
        vec![row(&[
            "source-archive",
            "http://releases.example.com/a.tar.gz",
            HASH_C,
            "application/gzip",
        ])],
        vec![row(&[
            "source-archive",
            "https://user:pass@releases.example.com/a.tar.gz",
            HASH_C,
            "application/gzip",
        ])],
        vec![row(&[
            "source-archive",
            "https://releases.example.com/a.tar.gz#frag",
            HASH_C,
            "application/gzip",
        ])],
        vec![row(&[
            "source-archive",
            "https://releases.example.com/a.tar.gz",
            &HASH_C.to_uppercase(),
            "application/gzip",
        ])],
        vec![row(&[
            "source-archive",
            "https://releases.example.com/a.tar.gz",
            HASH_C,
            "not-a-mime",
        ])],
        vec![row(&[
            "source-archive",
            "https://releases.example.com/a.tar.gz",
            HASH_C,
        ])],
        vec![
            row(&[
                "source-archive",
                "https://releases.example.com/a.tar.gz",
                HASH_C,
                "application/gzip",
            ]),
            row(&[
                "source-archive",
                "https://releases.example.com/b.tar.gz",
                HASH_B,
                "application/gzip",
            ]),
        ],
    ] {
        let mut tags = vec![row(&["x", HASH_A])];
        tags.extend(bad_archive);
        let manifest =
            NappletManifest::from_event(&build_event(KIND_NAPPLET_ROOT, "desc", tags)).unwrap();
        assert_eq!(manifest.source_archive, None);
    }
}

#[test]
fn snapshot_lineage_a_and_upper_a_decode_only_on_5129() {
    let parent = Coordinate::new(KIND_NAPPLET_NAMED, other_author()).identifier("upstream-app");
    let root = Coordinate::new(KIND_NAPPLET_ROOT, author());

    // 2-element and 3-element (with NIP-01 relay hint) both accepted on 5129
    let snap = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_SNAPSHOT,
        "Pinned fork",
        [
            row(&["x", HASH_A]),
            row(&["a", &parent.to_string(), "wss://relay.example"]),
            row(&["A", &root.to_string()]),
        ],
    ))
    .unwrap();
    assert_eq!(snap.parent, Some(parent.clone()));
    assert_eq!(snap.root, Some(root.clone()));

    // Ignored on 15129 and 35129
    let root_manifest = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "Root",
        [
            row(&["x", HASH_A]),
            row(&["a", &parent.to_string()]),
            row(&["A", &root.to_string()]),
        ],
    ))
    .unwrap();
    assert_eq!(root_manifest.parent, None);
    assert_eq!(root_manifest.root, None);

    let named_manifest = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_NAMED,
        "Named",
        [
            Tag::identifier("app"),
            row(&["x", HASH_A]),
            row(&["a", &parent.to_string()]),
            row(&["A", &root.to_string()]),
        ],
    ))
    .unwrap();
    assert_eq!(named_manifest.parent, None);
    assert_eq!(named_manifest.root, None);

    // Malformed, non-napplet kind, empty 35129 d, non-empty 15129 d, or repeated -> ignored
    let non_napplet = Coordinate::new(30023, author()).identifier("post");
    let bad_named = Coordinate::new(KIND_NAPPLET_NAMED, author());
    let bad_root = Coordinate::new(KIND_NAPPLET_ROOT, author()).identifier("nope");
    for bad_lineage in [
        vec![row(&["a", "not-a-coord"])],
        vec![row(&["a", &non_napplet.to_string()])],
        vec![row(&["a", &bad_named.to_string()])],
        vec![row(&["a", &bad_root.to_string()])],
        vec![
            row(&["a", &parent.to_string()]),
            row(&["a", &root.to_string()]),
        ],
    ] {
        let mut tags = vec![row(&["x", HASH_A])];
        tags.extend(bad_lineage);
        let manifest =
            NappletManifest::from_event(&build_event(KIND_NAPPLET_SNAPSHOT, "desc", tags)).unwrap();
        assert_eq!(manifest.parent, None);
    }
}

#[test]
fn edge_case_regressions_title_icon_case_and_url_scp_hardening() {
    // 1. Empty `title` before a valid `title` does not suppress the valid title.
    let titled = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["title", ""]),
            row(&["title"]),
            row(&["title", "My App"]),
        ],
    ))
    .unwrap();
    assert_eq!(titled.title.as_deref(), Some("My App"));

    // 5. Case-insensitive `icon` MIME matching (aligned with `screenshot`).
    for mime in ["IMAGE/PNG", "Image/Jpeg", "image/WEBP"] {
        let iconed = NappletManifest::from_event(&build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [row(&["x", HASH_A]), row(&["icon", HASH_B, mime])],
        ))
        .unwrap();
        assert_eq!(
            iconed.icon,
            Some(NappletIcon {
                sha256: HASH_B.to_owned(),
                mime_type: mime.to_owned(),
            })
        );
    }

    // 2. Archive URL: uppercase HTTPS accepted; whitespace, control chars, and backslashes rejected.
    let upper_archive = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&[
                "source-archive",
                "HTTPS://releases.example.com/napplet.tar.gz",
                HASH_C,
                "application/gzip",
            ]),
        ],
    ))
    .unwrap();
    assert_eq!(
        upper_archive
            .source_archive
            .as_ref()
            .map(|a| a.url.as_str()),
        Some("HTTPS://releases.example.com/napplet.tar.gz")
    );

    for bad_archive_url in [
        "https://releases.example.com/a b.tar.gz",
        "https://releases.example.com/a\nb.tar.gz",
        "https://releases.example.com/a\x07b.tar.gz",
        "https://releases.example.com\\a.tar.gz",
    ] {
        let manifest = NappletManifest::from_event(&build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [
                row(&["x", HASH_A]),
                row(&[
                    "source-archive",
                    bad_archive_url,
                    HASH_C,
                    "application/gzip",
                ]),
            ],
        ))
        .unwrap();
        assert_eq!(
            manifest.source_archive, None,
            "expected archive URL {bad_archive_url:?} to be rejected"
        );
    }

    // 3 & 4. Source location: uppercase scheme accepted; non-hierarchical scheme://, nostr:///,
    // backslashes, control chars, and dot/empty-label scp hosts rejected.
    for valid_source in [
        "HTTPS://git.example.com/owner/napplet.git",
        "NOSTR://naddr1qqexample",
        "git@localhost:owner/napplet.git",
    ] {
        let manifest = NappletManifest::from_event(&build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [row(&["x", HASH_A]), row(&["source", valid_source])],
        ))
        .unwrap();
        assert_eq!(manifest.source.as_deref(), Some(valid_source));
    }

    for bad_source in [
        "https:example.com/a://b",
        "nostr:///",
        "nostr:////",
        "https://git.example.com/a\nb",
        "https://git.example.com\\owner/repo",
        ".:foo",
        "..:foo",
        ".example.com:owner/repo",
        "example.com.:owner/repo",
        "a..b.com:owner/repo",
        "foo\\bar.baz:qux",
        "git@.:owner/repo",
        "git@..:owner/repo",
        "git@foo\\bar:owner/repo",
    ] {
        let manifest = NappletManifest::from_event(&build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [row(&["x", HASH_A]), row(&["source", bad_source])],
        ))
        .unwrap();
        assert_eq!(
            manifest.source, None,
            "expected source {bad_source:?} to be rejected"
        );
    }
}

#[test]
fn rejects_nip5a_aggregate_x_tag_and_validates_server_origins() {
    for agg in [
        row(&["x", HASH_A, "aggregate"]),
        row(&["x", HASH_A, "AGGREGATE"]),
    ] {
        assert!(
            NappletManifest::from_event(&build_event(KIND_NAPPLET_ROOT, "desc", [agg])).is_err()
        );
    }

    // Aggregate marker still counts toward single-x cardinality.
    assert!(
        NappletManifest::from_event(&build_event(
            KIND_NAPPLET_ROOT,
            "desc",
            [row(&["x", HASH_A]), row(&["x", HASH_B, "aggregate"])],
        ))
        .is_err()
    );

    // Server tags: clean http/https origins normalized & deduplicated; malformed entries ignored.
    let event = build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["server", "https://blossom.example.com/"]),
            row(&["server", "HTTPS://BLOSSOM.EXAMPLE.COM"]),
            row(&["server", "http://127.0.0.1:8080/"]),
            row(&["server", "https://cdn.example.com:8443"]),
            row(&["server", "http://[::1]:9000/"]),
            // Malformed origins ignored without preventing decoding:
            row(&["server", "https://blossom.example.com/subpath"]),
            row(&["server", "https://blossom.example.com/subpath/.."]),
            row(&["server", "https://blossom.example.com/./"]),
            row(&["server", "https://blossom.example.com/.."]),
            row(&["server", "https://blossom.example.com//"]),
            row(&["server", "https://blossom.example.com?q=1"]),
            row(&["server", "https://blossom.example.com/?"]),
            row(&["server", "https://blossom.example.com#frag"]),
            row(&["server", "https://blossom.example.com/#"]),
            row(&["server", "https://user:pass@blossom.example.com"]),
            row(&["server", "https://@blossom.example.com"]),
            row(&["server", "file:///tmp/blobs"]),
            row(&["server", "ws://relay.example.com"]),
            row(&["server", "not-a-url"]),
            row(&["server", "https://blossom.example.com "]),
            row(&["server", "https://blossom.example.com\n"]),
            row(&["server", "https://blossom.example.com\\path"]),
            row(&["server", "https:///no-host"]),
            row(&["server", "https://a://b"]),
            row(&["server", ""]),
            row(&["server"]),
        ],
    );
    let manifest = NappletManifest::from_event(&event).unwrap();
    assert_eq!(
        manifest.servers,
        vec![
            "https://blossom.example.com",
            "http://127.0.0.1:8080",
            "https://cdn.example.com:8443",
            "http://[::1]:9000",
        ]
    );
}

#[test]
fn convention_intent_eligibility_exposed_capabilities_display_title_and_icon_extension() {
    let conv = NappletConvention::parse("napplet:feed/open").unwrap();
    assert_eq!(conv, NappletConvention::new("feed", "open").unwrap());
    assert_eq!(conv.as_identity(), "napplet:feed/open");
    assert_eq!(conv.to_string(), "napplet:feed/open");
    assert_eq!("napplet:feed/open".parse::<NappletConvention>(), Ok(conv));

    for bad in [
        "",
        "feed/open",
        "custom:feed/open",
        "NAPPLET:feed/open",
        "napplet:feed",
        "napplet:/open",
        "napplet:feed/",
        "napplet:feed/open/extra",
        "napplet:feed/open?id=1",
        "napplet:feed/open#frag",
        "napplet:feed/open now",
        "napplet:feed/open\n",
    ] {
        assert!(
            NappletConvention::parse(bad).is_err(),
            "expected {bad:?} to fail"
        );
    }

    let event = build_event(
        KIND_NAPPLET_NAMED,
        "desc",
        [
            Tag::identifier("feed-app"),
            row(&["x", HASH_A]),
            row(&["z", "feed"]),
            row(&["i", "napplet:feed/open", "author"]),
            row(&["i", "napplet:calendar/open"]), // archetype not declared in z -> ineligible
            row(&["i", "custom:feed/open"]),      // non-napplet convention -> ineligible
            row(&["R", "relay"]),
            row(&["R", "signer"]),
            row(&["O", "intent"]),
            row(&["O", "theme"]),
            row(&["O", "relay"]), // overlaps R -> deduplicated in exposed_capabilities
            row(&["icon", HASH_B, "image/jpeg"]),
        ],
    );
    let manifest = NappletManifest::from_event(&event).unwrap();

    // display_title falls back to identifier when title is absent, and None on untitled root/snapshot.
    assert_eq!(manifest.display_title(), Some("feed-app"));
    let untitled_root = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [row(&["x", HASH_A])],
    ))
    .unwrap();
    assert_eq!(untitled_root.display_title(), None);

    // NappletIcon::extension
    assert_eq!(manifest.icon.as_ref().unwrap().extension(), "jpg");
    let png_icon = NappletIcon {
        sha256: HASH_B.to_owned(),
        mime_type: "IMAGE/PNG".to_owned(),
    };
    assert_eq!(png_icon.extension(), "png");
    let webp_icon = NappletIcon {
        sha256: HASH_B.to_owned(),
        mime_type: "image/webp".to_owned(),
    };
    assert_eq!(webp_icon.extension(), "webp");

    // Intents & conventions
    assert_eq!(
        manifest.intents[0].convention(),
        Some(NappletConvention::new("feed", "open").unwrap())
    );
    assert_eq!(manifest.intents[2].convention(), None);
    let eligible: Vec<&str> = manifest
        .eligible_intents()
        .into_iter()
        .map(|i| i.identity.as_str())
        .collect();
    assert_eq!(eligible, vec!["napplet:feed/open"]);
    assert!(manifest.supports_intent("napplet:feed/open"));
    assert!(!manifest.supports_intent("napplet:calendar/open"));
    assert!(!manifest.supports_intent("custom:feed/open"));

    // exposed_capabilities: (R ∪ O) ∩ available, deduplicated in declaration order
    assert_eq!(
        manifest.exposed_capabilities(["theme", "relay", "payments"]),
        vec!["relay", "theme"]
    );
    assert_eq!(
        manifest.exposed_capabilities(["relay", "signer", "intent", "theme"]),
        vec!["relay", "signer", "intent", "theme"]
    );

    // is_intent_handler_for: needs R subset, "intent" in R|O AND available, and >=1 eligible intent
    assert!(manifest.is_intent_handler_for(["relay", "signer", "intent"]));
    assert!(!manifest.is_intent_handler_for(["relay", "signer"])); // shell lacks intent
    assert!(!manifest.is_intent_handler_for(["relay", "intent"])); // missing required signer

    // Manifest without "intent" in R or O is never an intent handler.
    let no_intent_cap = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["z", "feed"]),
            row(&["i", "napplet:feed/open"]),
            row(&["R", "relay"]),
        ],
    ))
    .unwrap();
    assert!(!no_intent_cap.is_intent_handler_for(["relay", "intent"]));

    // Manifest with "intent" in R but no eligible intents is not an intent handler.
    let no_eligible = NappletManifest::from_event(&build_event(
        KIND_NAPPLET_ROOT,
        "desc",
        [
            row(&["x", HASH_A]),
            row(&["z", "notes"]),
            row(&["i", "napplet:feed/open"]),
            row(&["R", "intent"]),
        ],
    ))
    .unwrap();
    assert!(!no_eligible.is_intent_handler_for(["intent"]));
}

#[test]
fn discovery_and_lineage_filters_match_expected_tags() {
    let living = snapshot(&napplets_filter());
    assert_eq!(living.kinds, Some(BTreeSet::from([15129, 35129])));

    let parent = Coordinate::new(KIND_NAPPLET_NAMED, author()).identifier("calendar");
    let root = Coordinate::new(KIND_NAPPLET_ROOT, other_author());

    let snaps = snapshot(&snapshots_of_filter(parent.clone()));
    assert_eq!(snaps.kinds, Some(BTreeSet::from([5129])));
    assert_eq!(
        snaps
            .generic_tags
            .get(&fava_primitives::SingleLetterTag::LOWERCASE_A),
        Some(&BTreeSet::from([parent.to_string()]))
    );

    let lineage = snapshot(&lineage_of_filter([root.clone()]));
    assert_eq!(lineage.kinds, Some(BTreeSet::from([5129])));
    assert_eq!(
        lineage
            .generic_tags
            .get(&fava_primitives::SingleLetterTag::UPPERCASE_A),
        Some(&BTreeSet::from([root.to_string()]))
    );

    let composed = snapshot(
        &napplets_filter()
            .archetypes("calendar")
            .intents("napplet:calendar/open")
            .required_capabilities("relay")
            .optional_capabilities("theme"),
    );
    assert_eq!(composed.kinds, Some(BTreeSet::from([15129, 35129])));
    assert_eq!(
        composed
            .generic_tags
            .get(&fava_primitives::SingleLetterTag::from_char('z').unwrap()),
        Some(&BTreeSet::from(["calendar".to_owned()]))
    );
    assert_eq!(
        composed
            .generic_tags
            .get(&fava_primitives::SingleLetterTag::from_char('i').unwrap()),
        Some(&BTreeSet::from(["napplet:calendar/open".to_owned()]))
    );
    assert_eq!(
        composed
            .generic_tags
            .get(&fava_primitives::SingleLetterTag::UPPERCASE_R),
        Some(&BTreeSet::from(["relay".to_owned()]))
    );
    assert_eq!(
        composed
            .generic_tags
            .get(&fava_primitives::SingleLetterTag::from_char('O').unwrap()),
        Some(&BTreeSet::from(["theme".to_owned()]))
    );
}
