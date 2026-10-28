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

/// Waits until any of `changes` wakes. A cursor whose value closed is dropped from the wait;
/// when every one has closed, nothing can change any more and this is `Err`.
pub(crate) async fn any_changed(changes: Vec<fava_live::Changes>) -> Result<(), fava_live::Closed> {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::Poll;

    type Wake = Pin<Box<dyn Future<Output = Result<(), fava_live::Closed>> + Send>>;
    let mut waits: Vec<Wake> = changes
        .into_iter()
        .map(|mut change| Box::pin(async move { change.changed().await }) as Wake)
        .collect();
    std::future::poll_fn(|cx| {
        let mut at = 0;
        while at < waits.len() {
            match waits[at].as_mut().poll(cx) {
                Poll::Ready(Ok(())) => return Poll::Ready(Ok(())),
                Poll::Ready(Err(_)) => {
                    drop(waits.swap_remove(at));
                }
                Poll::Pending => at += 1,
            }
        }
        if waits.is_empty() {
            Poll::Ready(Err(fava_live::Closed))
        } else {
            Poll::Pending
        }
    })
    .await
}
