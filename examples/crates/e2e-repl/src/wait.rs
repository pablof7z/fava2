//! The one wait on a live value.

use fava_live::{Capture, Live};

use crate::output::CommandError;

/// Waits until `done` holds for `live`'s value, rereading it on each wake.
/// `done` returns `Err` to stop early on a value that can never become
/// right (a relay closed the REQ, two winners). No deadline of its own:
/// the engine bounds every command at 30 s.
/// Consumes wakes from the view's own cursor, so a later `live.changed()`
/// on the same view waits for a change after this one returned.
pub async fn wait_until<T: Send + Sync + 'static>(
    live: &mut Live<T>,
    mut done: impl FnMut(&T) -> Result<bool, CommandError>,
) -> Result<Capture<T>, CommandError> {
    loop {
        let level = live.capture();
        if done(level.value())? {
            return Ok(level);
        }
        live.changed()
            .await
            .map_err(|_| CommandError::new("the observation closed"))?;
    }
}
