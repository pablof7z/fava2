//! Nostr relay wire messages.
#![doc = include_str!("../README.md")]

mod wire;

pub use wire::{InboundFrame, OutboundFrame, WireError, decode, encode};
