use fava_primitives::Tag;
use url::Url;

use crate::manifest::{is_lowercase_hex, is_lowercase_sha256, is_mime_type};

/// An independently downloadable source archive declared by a `source-archive` tag.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletSourceArchive {
    /// Absolute HTTPS URL without credentials or a fragment.
    pub url: String,
    /// Lowercase-hex SHA-256 of the archive bytes before decompression.
    pub sha256: String,
    /// Declared archive MIME type.
    pub mime_type: String,
}

#[derive(Default)]
pub(crate) struct SourceMetadata {
    pub source: Option<String>,
    pub source_commit: Option<String>,
    pub source_archive: Option<NappletSourceArchive>,
}

/// Parses `source`, `source-commit`, and `source-archive` tags per NIP-5D Source rules.
/// Malformed or repeated tags are ignored and never reject the manifest.
pub(crate) fn parse_source_metadata(tags: &[Tag]) -> SourceMetadata {
    let source = single_exact_tag(tags, "source", 2)
        .filter(|tag| is_source_location(&tag[1]))
        .map(|tag| tag[1].clone());

    let source_commit = if source.is_some() {
        single_exact_tag(tags, "source-commit", 2)
            .filter(|tag| is_git_commit(&tag[1]))
            .map(|tag| tag[1].clone())
    } else {
        None
    };

    let source_archive = single_exact_tag(tags, "source-archive", 4).and_then(|tag| {
        let (archive_url, sha256, mime_type) = (&tag[1], &tag[2], &tag[3]);
        (is_archive_url(archive_url) && is_lowercase_sha256(sha256) && is_mime_type(mime_type))
            .then(|| NappletSourceArchive {
                url: archive_url.clone(),
                sha256: sha256.clone(),
                mime_type: mime_type.clone(),
            })
    });

    SourceMetadata {
        source,
        source_commit,
        source_archive,
    }
}

fn single_exact_tag<'a>(tags: &'a [Tag], name: &str, expected_len: usize) -> Option<&'a Tag> {
    let mut matches = tags.iter().filter(|tag| tag.kind() == name);
    let first = matches.next()?;
    if matches.next().is_some() || first.len() != expected_len {
        return None;
    }
    Some(first)
}

fn is_git_commit(value: &str) -> bool {
    is_lowercase_hex(value, 40) || is_lowercase_hex(value, 64)
}

/// Whether `value` is an accepted NIP-5D `source` location: an absolute `http`, `https`, `ssh`,
/// `git`, or `nostr` (`nostr://<naddr>`) URL, or Git's scp-like `[user@]host:path` syntax.
/// Local paths and `file:` URLs are rejected.
fn is_source_location(value: &str) -> bool {
    if value.is_empty()
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        || is_windows_drive(value)
    {
        return false;
    }
    if let Some((scheme, rest)) = value.split_once("://") {
        if value.contains('\\') {
            return false;
        }
        return match scheme.to_ascii_lowercase().as_str() {
            "http" | "https" | "ssh" | "git" => {
                Url::parse(value).is_ok_and(|parsed| parsed.host_str().is_some())
            }
            "nostr" => {
                !rest.is_empty() && !rest.starts_with('/') && rest.bytes().any(|b| b != b'/')
            }
            _ => false,
        };
    }
    is_scp_location(value)
}

fn is_windows_drive(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}

/// Git scp-like `[user@]host:path`, excluding URLs (`://`) and non-host schemes like `mailto:`.
fn is_scp_location(value: &str) -> bool {
    if value.contains("://") {
        return false;
    }
    let Some((authority, path)) = value.split_once(':') else {
        return false;
    };
    if authority.is_empty()
        || path.is_empty()
        || authority.contains('/')
        || authority.contains('\\')
    {
        return false;
    }
    match authority.split_once('@') {
        Some((user, host)) => {
            !user.is_empty() && !user.contains('@') && is_valid_scp_host(host, false)
        }
        None => is_valid_scp_host(authority, true),
    }
}

fn is_valid_scp_host(host: &str, require_dot: bool) -> bool {
    if host.is_empty() || host.contains('@') || host.contains('/') || host.contains('\\') {
        return false;
    }
    if require_dot && !host.contains('.') {
        return false;
    }
    host.split('.').all(|label| !label.is_empty())
}

/// Absolute HTTPS URL without credentials (`user:pass@`), whitespace, control characters,
/// backslashes, or `#` fragment.
fn is_archive_url(value: &str) -> bool {
    if value.is_empty()
        || value.contains('#')
        || value.contains('\\')
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return false;
    }
    let Some((scheme, after_scheme)) = value.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let Ok(parsed) = Url::parse(value) else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.host_str().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.fragment().is_none()
}
