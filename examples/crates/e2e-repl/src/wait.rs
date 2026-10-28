//! The one wait on a live value.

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
