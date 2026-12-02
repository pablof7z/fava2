use super::*;

/// A lazy keyed set of ordinary subscription descriptions. A consumer such as a feed owns the
/// children it creates; this description only starts and retains the key/discovery query.
#[must_use = "a subscription set does nothing until `.start()`"]
pub struct SubscriptionSet<K> {
    keys: LiveQuery<K>,
    factory: Arc<dyn Fn(&K) -> SubscribeBuilder + Send + Sync>,
}

impl<K> Clone for SubscriptionSet<K> {
    fn clone(&self) -> Self {
        Self {
            keys: self.keys.clone(),
            factory: Arc::clone(&self.factory),
        }
    }
}

impl<K: Ord + Clone + Send + Sync + 'static> LiveQuery<K> {
    /// Describes one ordinary subscription for each selected key. It starts no children and
    /// supplies no head/page lifecycle; the owner consuming the set controls those operations.
    pub fn subscriptions(
        self,
        factory: impl Fn(&K) -> SubscribeBuilder + Send + Sync + 'static,
    ) -> SubscriptionSet<K> {
        SubscriptionSet {
            keys: self,
            factory: Arc::new(factory),
        }
    }
}

impl<K: Ord + Clone + Send + Sync + 'static> SubscriptionSet<K> {
    /// Starts discovery. Builders made from this handle retain the bound upstream query
    /// context, even when the consumer changes their event filters for a page.
    pub fn start(self) -> StartedSubscriptionSet<K> {
        StartedSubscriptionSet {
            keys: self.keys.start(),
            factory: self.factory,
        }
    }
}

/// A started subscription-description source. This handle controls discovery only. Its consumer
/// owns the subscriptions it starts from [`builder`](Self::builder).
pub struct StartedSubscriptionSet<K> {
    keys: ValueSubscription<K>,
    factory: Arc<dyn Fn(&K) -> SubscribeBuilder + Send + Sync>,
}

impl<K: Ord + Clone + Send + Sync + 'static> StartedSubscriptionSet<K> {
    /// The current keys. Keeping a clone retains discovery until its final holder is released.
    pub fn keys(&self) -> Live<BTreeSet<K>> {
        self.keys.live()
    }

    /// An ordinary builder with captured ancestors bound in their discovery context. The
    /// consumer may use `with_filters` for paging without losing those bindings.
    pub fn builder(&self, key: &K) -> SubscribeBuilder {
        let mut builder = (self.factory)(key);
        builder.capture = Some(Arc::new(Bindings::combine(
            builder
                .capture
                .iter()
                .map(Arc::as_ref)
                .chain([self.keys.bindings.as_ref()]),
        )));
        builder
    }

    /// Discovery's relay requests, excluding children owned by the consumer.
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.keys.requests()
    }

    /// Releases discovery's relay work; already known or independently arriving values remain
    /// visible. The consumer separately closes its child subscriptions.
    pub fn close(&self) {
        self.keys.close();
    }

    /// Stops discovery. The consumer separately stops its child subscriptions.
    pub fn stop(&self) {
        self.keys.stop();
    }
}
