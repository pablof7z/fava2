//! NIP-11 relay metadata document.

use fava_primitives::PublicKey;
use serde::Serialize;

/// Default NIPs supported by every `fava-relay-server` instance without NIP-42 enabled.
pub(crate) const DEFAULT_SUPPORTED_NIPS: [u16; 4] = [1, 9, 11, 40];

/// Caller-configured NIP-11 relay information document served over HTTP on the relay endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct RelayInfo {
    /// Human-readable name of the relay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Detailed description of the relay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Administrative contact public key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pubkey: Option<PublicKey>,
    /// Administrative contact URI (for example `mailto:...`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    /// List of NIP numbers supported by the relay.
    pub supported_nips: Vec<u16>,
    /// Software URL or identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub software: Option<String>,
    /// Software version string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Optional NIP-11 `limitation` object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limitation: Option<serde_json::Value>,
    /// Additional custom top-level NIP-11 fields.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for RelayInfo {
    fn default() -> Self {
        Self {
            name: None,
            description: None,
            pubkey: None,
            contact: None,
            supported_nips: DEFAULT_SUPPORTED_NIPS.to_vec(),
            software: None,
            version: None,
            limitation: None,
            extra: serde_json::Map::new(),
        }
    }
}

impl RelayInfo {
    /// Populates `[1, 9, 11, 40]` if `supported_nips` is empty, appends `42` when NIP-42 auth is
    /// enabled, extends with `extra_nips`, and deduplicates/sorts `supported_nips`.
    pub(crate) fn finalize(mut self, auth_enabled: bool, extra_nips: &[u16]) -> Self {
        if self.supported_nips.is_empty() {
            self.supported_nips = DEFAULT_SUPPORTED_NIPS.to_vec();
        }
        if auth_enabled {
            self.supported_nips.push(42);
        }
        self.supported_nips.extend(extra_nips.iter().copied());
        self.supported_nips.sort_unstable();
        self.supported_nips.dedup();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_populates_standard_nips_and_finalize_adds_nip42() {
        let info = RelayInfo::default();
        assert_eq!(info.supported_nips, vec![1, 9, 11, 40]);

        let with_auth = info.clone().finalize(true, &[]);
        assert_eq!(with_auth.supported_nips, vec![1, 9, 11, 40, 42]);

        let with_extra = info.finalize(false, &[77, 11, 50]);
        assert_eq!(with_extra.supported_nips, vec![1, 9, 11, 40, 50, 77]);

        let empty = RelayInfo {
            supported_nips: Vec::new(),
            ..Default::default()
        };
        assert_eq!(
            empty.clone().finalize(false, &[]).supported_nips,
            vec![1, 9, 11, 40]
        );
        assert_eq!(
            empty.clone().finalize(false, &[77]).supported_nips,
            vec![1, 9, 11, 40, 77]
        );
        assert_eq!(
            empty.finalize(true, &[77, 42]).supported_nips,
            vec![1, 9, 11, 40, 42, 77]
        );

        let custom = RelayInfo {
            supported_nips: vec![11, 1, 42, 1],
            ..Default::default()
        };
        assert_eq!(
            custom.finalize(true, &[77, 11]).supported_nips,
            vec![1, 11, 42, 77]
        );
    }
}
