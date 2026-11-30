use std::collections::BTreeMap;
use std::time::Duration;

use fava_primitives::Tag;

use crate::manifest::{is_lowercase_sha256, is_mime_type};

/// Pixel dimensions (`dim <width>x<height>`) for a screenshot or preview video.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletDimensions {
    pub width: u32,
    pub height: u32,
}

/// A content-addressed screenshot or preview video declaration (`screenshot` / `preview`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletMedia {
    /// Lowercase-hex SHA-256 of the complete media bytes (`x`).
    pub sha256: String,
    /// Declared MIME type (`m`), when present and supported.
    pub mime_type: Option<String>,
    /// Pixel dimensions (`dim`), when present and well-formed.
    pub dimensions: Option<NappletDimensions>,
    /// Byte size (`size`), when present and well-formed.
    pub size: Option<u64>,
    /// Preview video duration (`duration`), in seconds; always `None` on screenshots.
    pub duration: Option<Duration>,
    /// Accessible description (`alt`), when present and non-empty.
    pub alt: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MediaKind {
    Screenshot,
    Preview,
}

/// Parses `screenshot` tags (preserving order, dropping unusable ones) and at most one `preview`
/// tag (ignored if repeated or unusable) per NIP-5D Presentation media.
pub(crate) fn parse_presentation_media(tags: &[Tag]) -> (Vec<NappletMedia>, Option<NappletMedia>) {
    let screenshots = tags
        .iter()
        .filter(|tag| tag.kind() == "screenshot")
        .filter_map(|tag| parse_media_tag(tag, MediaKind::Screenshot))
        .collect();

    let previews: Vec<&Tag> = tags.iter().filter(|tag| tag.kind() == "preview").collect();
    let preview = match previews.as_slice() {
        [only] => parse_media_tag(only, MediaKind::Preview),
        _ => None,
    };

    (screenshots, preview)
}

fn parse_media_tag(tag: &Tag, kind: MediaKind) -> Option<NappletMedia> {
    let mut fields: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for entry in &tag.as_slice()[1..] {
        // NIP-92 `key value` encoding, split at the first ASCII space.
        let (key, value) = match entry.split_once(' ') {
            Some((key, value)) => (key, value),
            None => (entry.as_str(), ""),
        };
        fields.entry(key).or_default().push(value);
    }

    let hashes = fields.get("x")?;
    if hashes.len() != 1 || !is_lowercase_sha256(hashes[0]) {
        return None;
    }
    let sha256 = hashes[0].to_owned();

    let single = |key: &str| -> Option<&str> {
        let values = fields.get(key)?;
        (values.len() == 1).then_some(values[0])
    };

    // Valid MIME types that cannot match a supported format for this media kind make the entry
    // unusable; malformed syntax or repeated `m` fields are ignored as optional fields.
    let mime_type = match single("m").filter(|value| is_mime_type(value)) {
        Some(value) => {
            let lower = value.to_ascii_lowercase();
            let supported = match kind {
                MediaKind::Screenshot => {
                    matches!(lower.as_str(), "image/png" | "image/jpeg" | "image/webp")
                }
                MediaKind::Preview => lower.starts_with("video/"),
            };
            if !supported {
                return None;
            }
            Some(value.to_owned())
        }
        None => None,
    };

    let dimensions = single("dim").and_then(parse_dimensions);
    let size = single("size").and_then(parse_nonneg_u64);
    let duration = match kind {
        MediaKind::Preview => single("duration").and_then(parse_duration_seconds),
        MediaKind::Screenshot => None,
    };
    let alt = single("alt")
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);

    Some(NappletMedia {
        sha256,
        mime_type,
        dimensions,
        size,
        duration,
        alt,
    })
}

fn parse_dimensions(text: &str) -> Option<NappletDimensions> {
    let (width, height) = text.split_once('x')?;
    Some(NappletDimensions {
        width: parse_positive_u32(width)?,
        height: parse_positive_u32(height)?,
    })
}

fn parse_positive_u32(text: &str) -> Option<u32> {
    let bytes = text.as_bytes();
    if bytes.is_empty()
        || !matches!(bytes[0], b'1'..=b'9')
        || !bytes.iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    text.parse().ok()
}

fn parse_nonneg_u64(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return None;
    }
    text.parse().ok()
}

/// Parses a non-negative finite decimal number of seconds (`0`, `8`, `8.5`, `12.345`) into a
/// `Duration`. Sub-nanosecond digits are truncated after validating they are ASCII digits.
pub(crate) fn parse_duration_seconds(text: &str) -> Option<Duration> {
    match text.split_once('.') {
        None => Some(Duration::from_secs(parse_nonneg_u64(text)?)),
        Some((whole, frac)) => {
            let secs = parse_nonneg_u64(whole)?;
            if frac.is_empty() || !frac.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let mut nanos: u32 = 0;
            let mut scale: u32 = 100_000_000;
            for byte in frac.bytes().take(9) {
                nanos += u32::from(byte - b'0') * scale;
                scale /= 10;
            }
            Some(Duration::new(secs, nanos))
        }
    }
}
