use crate::ParseError;
use crate::hex::hex_value;

hex_value!(
    /// A Nostr event id: the SHA-256 of the event's NIP-01 serialization.
    EventId,
    32
);

hex_value!(
    /// An author's x-only secp256k1 public key.
    PublicKey,
    32
);

hex_value!(
    /// A BIP-340 Schnorr signature.
    Signature,
    64
);

impl PublicKey {
    /// The key as a secp256k1 x-only key, or an error when the bytes are not a point on the curve.
    pub fn xonly(&self) -> Result<secp256k1::XOnlyPublicKey, ParseError> {
        secp256k1::XOnlyPublicKey::from_byte_array(self.0)
            .map_err(|_| ParseError::new("public key is not a point on the curve"))
    }
}
