//! `fava_signer_local`: `LocalSigner`.

use fava_signer::Signer;
use fava_signer_local::LocalSigner;

use super::{native, params, this};
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::Value;

pub fn fava_signer_local() -> Module {
    Module {
        name: "fava_signer_local",
        types: vec![TypeBinding {
            name: "LocalSigner",
            widget: None,
            functions: vec![
                Function::sync(
                    "generate",
                    None,
                    params![],
                    "pub fn generate() -> Self",
                    "Generates a new random key.",
                    |_| Ok(native!(Signer, LocalSigner::generate())),
                ),
                Function::asynchronous(
                    "from_private_key_bytes",
                    None,
                    params![("bytes", "[u8; 32]")],
                    "pub fn from_private_key_bytes(bytes: [u8; 32]) -> Option<Self>",
                    "Wraps a private key given as hex, nsec or a password-protected ncryptsec1, or null when it is not a valid secp256k1 private key.",
                    |call| async move {
                        let bytes = call.private_key(0).await?;
                        Ok(LocalSigner::from_private_key_bytes(bytes)
                            .map_or(Value::Null, |signer| native!(Signer, signer)))
                    },
                ),
                Function::sync(
                    "public_key",
                    Some(Receiver::Ref),
                    params![],
                    "fn public_key(&self) -> PublicKey",
                    "The wrapped key's public key.",
                    |call| Ok(native!(PublicKey, this!(call, Signer).public_key())),
                ),
                Function::sync(
                    "private_key_bytes",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn private_key_bytes(&self) -> [u8; 32]",
                    "The private key bytes, as hex.",
                    |call| {
                        Ok(Value::Text(
                            this!(call, Signer)
                                .private_key_bytes()
                                .iter()
                                .map(|byte| format!("{byte:02x}"))
                                .collect(),
                        ))
                    },
                ),
            ],
        }],
        functions: Vec::new(),
    }
}
