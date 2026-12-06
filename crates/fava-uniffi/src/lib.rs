//! What every fava2 UniFFI projection shares.
#![doc = include_str!("../README.md")]

use std::future::Future;
use std::sync::{Arc, OnceLock};

use tokio::runtime::{EnterGuard, Runtime};
use tokio::task::AbortHandle;

pub use fava_live::{Changes, Live};
pub use fava_uniffi_macros::export;

// The `export` attribute names this crate by its public name in the code it writes.
extern crate self as fava_uniffi;

uniffi::setup_scaffolding!();

/// The 32 bytes of a private key, which Swift reads as `Data`.
///
/// Every projection that carries a private key uses this one type, through
/// `uniffi::use_remote_type!(fava_uniffi::PrivateKeyBytes)`.
pub type PrivateKeyBytes = [u8; 32];

uniffi::custom_type!(PrivateKeyBytes, Vec<u8>, {
    remote,
    try_lift: |bytes| Ok(PrivateKeyBytes::try_from(bytes).map_err(|bytes| {
        uniffi::deps::anyhow::anyhow!("a private key is 32 bytes, not {}", bytes.len())
    })?),
    lower: |bytes| bytes.to_vec(),
});

/// Lets a small `Clone` object type cross by value, in a record or enum field or as a bare
/// argument, as well as behind an `Arc`.
///
/// UniFFI's `Object` derive covers `Arc<T>`, `&T` and a returned `T`, but not `T` in a field or
/// argument. Swift sees the same object either way: a lowered `T` is a new handle to a copy, and
/// a lifted one is a copy of the object the handle points at. Used for keys, ids and signatures,
/// which are objects so that Swift has a distinct type for each and no way to build a malformed
/// one, and which `Nip19` and `Coordinate` carry by value.
#[macro_export]
macro_rules! by_value {
    ($($type:ty),+ $(,)?) => {$(
        unsafe impl<UT> ::uniffi::Lower<UT> for $type
        where
            $type: ::uniffi::FfiConverterArc<UT>,
        {
            type FfiType = <$type as ::uniffi::FfiConverterArc<UT>>::FfiType;

            fn lower(obj: Self) -> Self::FfiType {
                <$type as ::uniffi::FfiConverterArc<UT>>::lower(::std::sync::Arc::new(obj))
            }

            fn write(obj: Self, buf: &mut ::std::vec::Vec<u8>) {
                <$type as ::uniffi::FfiConverterArc<UT>>::write(::std::sync::Arc::new(obj), buf)
            }
        }

        unsafe impl<UT> ::uniffi::Lift<UT> for $type
        where
            $type: ::uniffi::FfiConverterArc<UT>,
        {
            type FfiType = <$type as ::uniffi::FfiConverterArc<UT>>::FfiType;

            fn try_lift(handle: Self::FfiType) -> ::uniffi::Result<Self> {
                Ok(::std::sync::Arc::unwrap_or_clone(
                    <$type as ::uniffi::FfiConverterArc<UT>>::try_lift(handle)?,
                ))
            }

            fn try_read(buf: &mut &[u8]) -> ::uniffi::Result<Self> {
                Ok(::std::sync::Arc::unwrap_or_clone(
                    <$type as ::uniffi::FfiConverterArc<UT>>::try_read(buf)?,
                ))
            }
        }
    )+};
}

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .thread_name("fava-uniffi")
            .enable_all()
            .build()
            .expect("the projection runtime starts")
    })
}

/// Enters the process-wide runtime, starting it on first use, until the guard drops.
///
/// [`export`] calls this around every synchronous projected call.
pub fn enter() -> EnterGuard<'static> {
    runtime().handle().enter()
}

/// Polls `future` with the runtime entered on every poll.
///
/// [`export`] wraps every `async` projected call in this. The foreign side polls a projected
/// future from whichever thread it likes, and a future that spawns or sleeps needs the runtime
/// entered each time.
pub async fn in_runtime<F: Future>(future: F) -> F::Output {
    let handle = runtime().handle().clone();
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|context| {
        let _entered = handle.enter();
        future.as_mut().poll(context)
    })
    .await
}

/// The foreign side's answer to a wake: it receives a live value's wake and rereads.
///
/// A wake means only that the value may have changed. The listener reads
/// [`snapshot`](live) again; a wake carries no value.
#[uniffi::export(with_foreign)]
#[async_trait::async_trait]
pub trait LiveListener: Send + Sync {
    /// Called once per wake, and not again until it returns, so changes that land meanwhile
    /// give one more call.
    async fn changed(&self);
}

/// A live value's listener, held by the foreign side. Dropping it stops the wakes and releases
/// what the wake task held.
#[derive(uniffi::Object)]
pub struct Listening {
    task: AbortHandle,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Runs `task` on the projection runtime until the returned `Listening` drops, which aborts it
/// and releases everything it holds.
///
/// A projection whose foreign listener is not a [`LiveListener`] (a feed's, which receives the
/// changes themselves) starts its delivery task with this. Take the cursor or queue the task
/// reads before calling it, so the foreign side's first read cannot miss a change.
pub fn listening(task: impl Future<Output = ()> + Send + 'static) -> Arc<Listening> {
    Arc::new(Listening {
        task: runtime().spawn(task).abort_handle(),
    })
}

/// Starts the task that wakes `listener` after each change `changes` reports.
///
/// [`live!`] calls this from `listen`; `changes` is taken before `listen` returns, so a change
/// between `listen` and the foreign side's first read gives a redundant wake instead of a lost
/// one.
pub fn listen(mut changes: Changes, listener: Arc<dyn LiveListener>) -> Arc<Listening> {
    listening(async move {
        while changes.changed().await.is_ok() {
            listener.changed().await;
        }
    })
}

/// Declares the UniFFI object that projects one live value, `Live<$value>`, `Live<Option<$value>>`
/// or, written `copy $value` / `clone $value`, a `Live` of a plain `Copy` or `Clone` value (such as
/// a `bool`, `u64`, or UniFFI record/enum) that crosses by value.
///
/// `snapshot()` is the current value, a handle (`nil` in Swift when the value is `None`; the
/// value itself in the `copy` and `clone` forms);
/// `listen(listener)` pushes a wake after each change (`LiveListener`). A list has no form: its
/// snapshot would cross every element per change, so a list reaches Swift as its own steps
/// (`fava-feed`'s `FeedChange`) through [`listening`]. `$value` is a UniFFI
/// object; in the `Option` form it is also `Clone`, because the snapshot hands Swift an object
/// where Rust holds an `Option`. The object has no constructor: the projected function that
/// returns a `Live` wraps it with `$name::new`. The crate documentation has an example.
#[macro_export]
macro_rules! live {
    (@declare [$(#[$meta:meta])*] $vis:vis $name:ident, $live:ty, $snapshot:ty, $view:ident => $read:expr) => {
        $(#[$meta])*
        #[derive(::uniffi::Object)]
        $vis struct $name {
            live: $crate::Live<$live>,
        }

        impl $name {
            /// Wraps the live value for the foreign side.
            $vis fn new(live: $crate::Live<$live>) -> ::std::sync::Arc<Self> {
                ::std::sync::Arc::new(Self { live })
            }
        }

        #[$crate::export]
        impl $name {
            /// The current value.
            pub fn snapshot(&self) -> $snapshot {
                let $view = &self.live;
                $read
            }

            /// Wakes `listener` after each change until the returned `Listening` drops.
            pub fn listen(
                &self,
                listener: ::std::sync::Arc<dyn $crate::LiveListener>,
            ) -> ::std::sync::Arc<$crate::Listening> {
                $crate::listen(self.live.changes(), listener)
            }
        }
    };
    ($(#[$meta:meta])* $vis:vis $name:ident, copy $value:ty) => {
        $crate::live!(
            @declare [$(#[$meta])*] $vis $name,
            $value,
            $value,
            live => *live.snapshot()
        );
    };
    ($(#[$meta:meta])* $vis:vis $name:ident, clone $value:ty) => {
        $crate::live!(
            @declare [$(#[$meta])*] $vis $name,
            $value,
            $value,
            live => (*live.snapshot()).clone()
        );
    };
    ($(#[$meta:meta])* $vis:vis $name:ident, Option<$value:ty>) => {
        $crate::live!(
            @declare [$(#[$meta])*] $vis $name,
            ::std::option::Option<$value>,
            ::std::option::Option<::std::sync::Arc<$value>>,
            live => live.snapshot().as_ref().as_ref().map(|value| ::std::sync::Arc::new(value.clone()))
        );
    };
    ($(#[$meta:meta])* $vis:vis $name:ident, $value:ty) => {
        $crate::live!(
            @declare [$(#[$meta])*] $vis $name,
            $value,
            ::std::sync::Arc<$value>,
            live => live.snapshot()
        );
    };
}

#[cfg(test)]
mod tests;
