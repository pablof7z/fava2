//! Tests and release diagnostics. They reach observations only through the change callback
//! that `FavaObservations::new` installs on a real `FavaEvents`.

mod burst;
mod filter;
mod ingestion;
mod observations;
mod routing;
mod support;
