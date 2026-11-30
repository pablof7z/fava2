//! Detached colored presentation cards for Blossom blob descriptors and server blob listings.

use fava_blossom::{BlobDescriptor, ServerUrl};
use fava_nip19::Nip19;
use fava_primitives::PublicKey;
use ratatui::text::{Line, Text};

use super::server_list_card::server_host;
use crate::bindings::card::{BLUE, DIM, FG, GREEN, age, bold, count, pad, short_id, styled};
use crate::render::Card;

pub(crate) fn format_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    if bytes < 1024 {
        format!("{bytes} B")
    } else if (bytes as f64) < MIB {
        format!("{:.1} KiB", bytes as f64 / KIB)
    } else if (bytes as f64) < GIB {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else {
        format!("{:.1} GiB", bytes as f64 / GIB)
    }
}

fn short_npub(key: PublicKey) -> String {
    let encoded = fava_nip19::encode(&Nip19::Npub(key)).expect("a public key encodes as npub");
    short_id(&encoded)
}

/// Detached colored card for a single [`BlobDescriptor`].
pub(crate) fn blob_card(descriptor: &BlobDescriptor) -> Card {
    let size = format_size(descriptor.size);
    let heading = match &descriptor.mime_type {
        Some(mime) if !mime.trim().is_empty() => format!("Blob · {size} · {mime}"),
        _ => format!("Blob · {size}"),
    };
    let mut lines = vec![
        Line::raw(heading),
        Line::from(vec![
            styled(format!("{}  ", pad("url", 8)), DIM),
            styled(descriptor.url.clone(), BLUE),
        ]),
        Line::from(vec![
            styled(format!("{}  ", pad("sha256", 8)), DIM),
            bold(descriptor.sha256.to_hex(), FG),
        ]),
        Line::from(vec![
            styled(format!("{}  ", pad("size", 8)), DIM),
            styled(format!("{size} ({} bytes)", descriptor.size), GREEN),
        ]),
    ];
    if let Some(mime) = &descriptor.mime_type
        && !mime.trim().is_empty()
    {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("type", 8)), DIM),
            styled(mime.clone(), FG),
        ]));
    }
    if descriptor.uploaded.as_secs() > 0 {
        lines.push(Line::from(vec![
            styled(format!("{}  ", pad("uploaded", 8)), DIM),
            styled(
                format!(
                    "{} ({})",
                    descriptor.uploaded.as_secs(),
                    age(descriptor.uploaded)
                ),
                DIM,
            ),
        ]));
    }
    Card::new(Text::from(lines))
}

/// Detached colored card for a list of [`BlobDescriptor`]s returned by `blossom_list`.
pub(crate) fn blob_list_card(
    server: &ServerUrl,
    pubkey: PublicKey,
    blobs: &[BlobDescriptor],
) -> Card {
    let mut lines = vec![
        Line::raw(format!(
            "Blossom blobs · {} on {}",
            count(blobs.len(), "blob"),
            server_host(server)
        )),
        Line::from(vec![
            styled("author  ", DIM),
            styled(short_npub(pubkey), FG),
        ]),
    ];

    if blobs.is_empty() {
        lines.push(Line::from(styled("No blobs listed on this server", DIM)));
    } else {
        for blob in blobs {
            let mut row = vec![
                bold(short_id(&blob.sha256.to_hex()), FG),
                styled(format!("  {:>9}", format_size(blob.size)), GREEN),
            ];
            let mime = blob
                .mime_type
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("application/octet-stream");
            row.push(styled(format!("  {mime}"), BLUE));
            if blob.uploaded.as_secs() > 0 {
                row.push(styled(format!("  {}", age(blob.uploaded)), DIM));
            }
            lines.push(Line::from(row));
        }
    }

    Card::new(Text::from(lines))
}

#[cfg(test)]
mod tests {
    use fava_blossom::BlobHash;
    use fava_primitives::Timestamp;

    use super::*;

    fn sample_blob(content: &[u8], mime: Option<&str>) -> BlobDescriptor {
        let hash = BlobHash::sha256(content);
        BlobDescriptor {
            url: format!("http://127.0.0.1:8080/{}.txt", hash.to_hex()),
            sha256: hash,
            size: content.len() as u64,
            mime_type: mime.map(str::to_owned),
            uploaded: Timestamp::from_secs(1_700_000_000),
        }
    }

    #[test]
    fn blob_card_formats_fields_with_colors_and_no_json() {
        let blob = sample_blob(b"hello blossom", Some("text/plain"));
        let card = blob_card(&blob);
        let plain = card.plain();
        assert!(plain.contains("Blob · 13 B · text/plain"), "{plain}");
        assert!(plain.contains(&blob.url), "{plain}");
        assert!(plain.contains(&blob.sha256.to_hex()), "{plain}");
        assert!(!plain.contains('{'), "{plain}");

        let styled_lines = card.lines(120);
        assert!(
            styled_lines
                .iter()
                .flat_map(|line| &line.spans)
                .any(|span| span.content.contains(&blob.url) && span.style.fg == Some(BLUE))
        );
        assert!(
            styled_lines
                .iter()
                .flat_map(|line| &line.spans)
                .any(|span| span.content.contains("13 B") && span.style.fg == Some(GREEN))
        );
    }

    #[test]
    fn blob_list_card_handles_empty_and_populated_listings() {
        let server = ServerUrl::parse("http://127.0.0.1:9000").unwrap();
        let pubkey = PublicKey::from_byte_array([0x22; 32]);

        let empty = blob_list_card(&server, pubkey, &[]);
        let plain = empty.plain();
        assert!(
            plain.contains("Blossom blobs · 0 blobs on 127.0.0.1:9000"),
            "{plain}"
        );
        assert!(plain.contains("No blobs listed on this server"), "{plain}");

        let one = sample_blob(b"payload-one", Some("text/plain"));
        let two = sample_blob(&vec![0u8; 2048], Some("application/octet-stream"));
        let list = blob_list_card(&server, pubkey, &[one.clone(), two]);
        let plain = list.plain();
        assert!(
            plain.contains("Blossom blobs · 2 blobs on 127.0.0.1:9000"),
            "{plain}"
        );
        assert!(plain.contains("11 B"), "{plain}");
        assert!(plain.contains("2.0 KiB"), "{plain}");
        assert!(plain.contains("text/plain"), "{plain}");
        assert!(!plain.contains('{'), "{plain}");
    }
}
