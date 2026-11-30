use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;
use std::sync::Arc;

use fava_primitives::{ParseError, PublicKey, Timestamp};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use url::Url;

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// A validated Blossom server base URL (`http` or `https` with a host).
///
/// Equality, ordering, and hashing normalize the parsed URL so `https://a.example` and
/// `https://a.example/` (and `https://a.example/prefix` and `https://a.example/prefix/`) compare
/// equal. [`ServerUrl::as_str`] preserves the trailing-slash spelling it was parsed from.
#[derive(Clone)]
#[cfg_attr(
    feature = "uniffi",
    derive(::uniffi::Object),
    ::uniffi::export(Eq, Hash)
)]
pub struct ServerUrl(Arc<ServerUrlInner>);

struct ServerUrlInner {
    normalized: Url,
    raw: String,
}

impl ServerUrl {
    /// Parses an `http` or `https` Blossom server base URL.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        if text.chars().any(char::is_whitespace) {
            return Err(ParseError::new("blossom server url contains whitespace"));
        }
        if text.contains(":///") {
            return Err(ParseError::new("blossom server url has no host"));
        }
        let mut separators = text.matches("://");
        if let (Some(_), Some(_)) = (separators.next(), separators.next()) {
            return Err(ParseError::new(
                "blossom server url has more than one scheme separator",
            ));
        }
        let url =
            Url::parse(text).map_err(|_| ParseError::new("blossom server url is malformed"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(ParseError::new(
                "blossom server url scheme is not http or https",
            ));
        }
        if !url.has_host() {
            return Err(ParseError::new("blossom server url has no host"));
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(ParseError::new(
                "blossom server url must not contain query or fragment",
            ));
        }
        Ok(Self::from_validated(url, text.ends_with('/')))
    }

    pub(crate) fn from_validated(mut url: Url, trailing_slash: bool) -> Self {
        let trimmed_path = url.path().trim_end_matches('/');
        if trimmed_path.is_empty() {
            if url.path() != "/" {
                url.set_path("/");
            }
        } else if trimmed_path != url.path() {
            let normalized_path = trimmed_path.to_owned();
            url.set_path(&normalized_path);
        }

        let base = url.as_str().trim_end_matches('/');
        let raw = if trailing_slash {
            format!("{base}/")
        } else {
            base.to_owned()
        };
        Self(Arc::new(ServerUrlInner {
            normalized: url,
            raw,
        }))
    }

    /// The URL in the spelling it was parsed from: with a trailing slash only if it had one.
    pub fn as_str(&self) -> &str {
        &self.0.raw
    }

    pub(crate) fn base(&self) -> &str {
        self.0.raw.trim_end_matches('/')
    }

    pub(crate) fn upload_url(&self) -> String {
        format!("{}/upload", self.base())
    }

    pub(crate) fn blob_url(&self, sha256: BlobHash, extension: Option<&str>) -> String {
        match extension {
            Some(ext) if !ext.is_empty() => {
                format!("{}/{}.{}", self.base(), sha256.to_hex(), ext)
            }
            _ => format!("{}/{}", self.base(), sha256.to_hex()),
        }
    }

    pub(crate) fn list_url(&self, pubkey: PublicKey) -> String {
        format!("{}/list/{}", self.base(), pubkey.to_hex())
    }
}

impl PartialEq for ServerUrl {
    fn eq(&self, other: &Self) -> bool {
        self.0.normalized == other.0.normalized
    }
}

impl Eq for ServerUrl {}

impl PartialOrd for ServerUrl {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ServerUrl {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.normalized.cmp(&other.0.normalized)
    }
}

impl Hash for ServerUrl {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.normalized.hash(state);
    }
}

impl fmt::Debug for ServerUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("ServerUrl")
            .field(&self.as_str())
            .finish()
    }
}

impl fmt::Display for ServerUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ServerUrl {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl Serialize for ServerUrl {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ServerUrl {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A 32-byte SHA-256 blob digest rendered as lowercase hex.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "uniffi",
    derive(::uniffi::Object),
    ::uniffi::export(Eq, Hash)
)]
pub struct BlobHash([u8; 32]);

impl BlobHash {
    /// Byte length.
    pub const LEN: usize = 32;

    /// Wraps 32 raw digest bytes.
    pub const fn from_byte_array(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Parses 64 hex digits (upper or lower case).
    pub fn from_hex(text: &str) -> Result<Self, ParseError> {
        let digits = text.as_bytes();
        if digits.len() != Self::LEN * 2 {
            return Err(ParseError::new("sha256 hex has the wrong length"));
        }
        let mut bytes = [0u8; Self::LEN];
        let (pairs, _) = digits.as_chunks::<2>();
        for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
            *byte = (hex_digit(*high)? << 4) | hex_digit(*low)?;
        }
        Ok(Self(bytes))
    }

    /// Computes the SHA-256 digest of `bytes`.
    pub fn sha256(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    /// The raw digest bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The raw digest bytes by value.
    pub const fn to_bytes(self) -> [u8; 32] {
        self.0
    }

    /// Lowercase 64-character hex string.
    pub fn to_hex(&self) -> String {
        let mut text = String::with_capacity(Self::LEN * 2);
        for byte in self.0 {
            text.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
            text.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
        }
        text
    }
}

fn hex_digit(byte: u8) -> Result<u8, ParseError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(ParseError::new(
            "sha256 hex has a character that is not a digit",
        )),
    }
}

impl fmt::Display for BlobHash {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_hex())
    }
}

impl fmt::Debug for BlobHash {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "BlobHash({})", self.to_hex())
    }
}

impl FromStr for BlobHash {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::from_hex(text)
    }
}

impl Serialize for BlobHash {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for BlobHash {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        Self::from_hex(&text).map_err(serde::de::Error::custom)
    }
}

/// A parsed Blossom blob URL of the form `<server>/<sha256>[.<ext>]`.
#[derive(Clone)]
#[cfg_attr(
    feature = "uniffi",
    derive(::uniffi::Object),
    ::uniffi::export(Eq, Hash)
)]
pub struct BlossomUrl {
    server: ServerUrl,
    sha256: BlobHash,
    extension: Option<String>,
    rendered: String,
}

impl BlossomUrl {
    /// Builds a Blossom URL from its server, digest, and optional file extension (with or without
    /// leading `.`).
    pub fn new(server: ServerUrl, sha256: BlobHash, extension: Option<String>) -> Self {
        let extension = extension
            .map(|ext| ext.trim_start_matches('.').to_owned())
            .filter(|ext| !ext.is_empty());
        let rendered = server.blob_url(sha256, extension.as_deref());
        Self {
            server,
            sha256,
            extension,
            rendered,
        }
    }

    /// Parses an `http` or `https` URL whose final path segment is `<64-hex-sha256>[.<ext>]`,
    /// preserving any base path prefix on [`BlossomUrl::server`].
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        if text.chars().any(char::is_whitespace) {
            return Err(ParseError::new("blossom url contains whitespace"));
        }
        if text.contains(":///") {
            return Err(ParseError::new("blossom url has no host"));
        }
        let mut separators = text.matches("://");
        if let (Some(_), Some(_)) = (separators.next(), separators.next()) {
            return Err(ParseError::new(
                "blossom url has more than one scheme separator",
            ));
        }
        let url = Url::parse(text).map_err(|_| ParseError::new("blossom url is malformed"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(ParseError::new("blossom url scheme is not http or https"));
        }
        if !url.has_host() {
            return Err(ParseError::new("blossom url has no host"));
        }

        let (prefix, sha256, extension) = {
            let path = url.path();
            let (prefix, last_segment) = path
                .rsplit_once('/')
                .ok_or_else(|| ParseError::new("blossom url has no blob path segment"))?;
            if last_segment.is_empty() {
                return Err(ParseError::new("blossom url has no blob path segment"));
            }

            let (sha256, extension) = match last_segment.split_once('.') {
                Some((hash_part, ext)) => {
                    if ext.is_empty() || ext.chars().any(char::is_whitespace) {
                        return Err(ParseError::new("blossom url has an invalid file extension"));
                    }
                    (BlobHash::from_hex(hash_part)?, Some(ext.to_owned()))
                }
                None => (BlobHash::from_hex(last_segment)?, None),
            };
            (prefix.to_owned(), sha256, extension)
        };

        let mut base_url = url;
        base_url.set_query(None);
        base_url.set_fragment(None);
        if prefix.is_empty() {
            base_url.set_path("/");
        } else {
            base_url.set_path(&prefix);
        }
        let server = ServerUrl::from_validated(base_url, false);
        Ok(Self::new(server, sha256, extension))
    }

    /// The Blossom server base URL extracted from this URL.
    pub fn server(&self) -> &ServerUrl {
        &self.server
    }

    /// The SHA-256 digest of the referenced blob.
    pub const fn sha256(&self) -> BlobHash {
        self.sha256
    }

    /// The optional file extension (without leading `.`).
    pub fn extension(&self) -> Option<&str> {
        self.extension.as_deref()
    }

    /// The rendered URL string (`<server>/<lowercase-sha256>[.<ext>]`).
    pub fn as_str(&self) -> &str {
        &self.rendered
    }
}

impl PartialEq for BlossomUrl {
    fn eq(&self, other: &Self) -> bool {
        self.server == other.server
            && self.sha256 == other.sha256
            && self.extension == other.extension
    }
}

impl Eq for BlossomUrl {}

impl PartialOrd for BlossomUrl {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BlossomUrl {
    fn cmp(&self, other: &Self) -> Ordering {
        (&self.server, self.sha256, &self.extension).cmp(&(
            &other.server,
            other.sha256,
            &other.extension,
        ))
    }
}

impl Hash for BlossomUrl {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.server.hash(state);
        self.sha256.hash(state);
        self.extension.hash(state);
    }
}

impl fmt::Debug for BlossomUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("BlossomUrl")
            .field(&self.as_str())
            .finish()
    }
}

impl fmt::Display for BlossomUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for BlossomUrl {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl Serialize for BlossomUrl {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BlossomUrl {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// BUD-02 JSON blob descriptor returned by upload and list endpoints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]
pub struct BlobDescriptor {
    /// Download URL returned by the server.
    pub url: String,
    /// SHA-256 digest of the blob.
    pub sha256: BlobHash,
    /// Blob size in bytes.
    pub size: u64,
    /// Optional MIME type (JSON field `"type"`).
    #[serde(rename = "type", default)]
    pub mime_type: Option<String>,
    /// Unix timestamp when the blob was uploaded (defaults to 0 if omitted by the server).
    #[serde(default)]
    pub uploaded: Timestamp,
}

/// Byte progress reported during streaming uploads and downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]
pub struct TransferProgress {
    /// Bytes transferred so far in the current server attempt.
    pub transferred: u64,
    /// Total expected bytes, when known.
    pub total: Option<u64>,
}
