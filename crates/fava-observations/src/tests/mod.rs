//! Tests and release diagnostics. They reach observations only through the change callback
//! that `FavaObservations::new` installs on a real `FavaEvents`.

mod burst;
mod ingestion;
mod match_cost;
mod mapped;
mod observations;
mod routing;
mod support;
