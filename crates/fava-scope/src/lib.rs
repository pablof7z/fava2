//! Immutable, partial operation policy for Fava.

use std::collections::BTreeSet;
use std::sync::Arc;

use nostr::prelude::PublicKey;
use nostr::types::RelayUrl;

/// Whether an operation participates in the event cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachePolicy {
    /// Read from and admit writes to the cache.
    Use,
    /// Neither read from nor admit writes to the cache.
    Skip,
}

/// How an operation acquires events from or sends events to relays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkPolicy {
    /// Ask routing to select relays.
    Routed,
    /// Perform no relay work.
    Off,
    /// Use exactly this relay set, including when the set is empty.
    Explicit(Arc<BTreeSet<RelayUrl>>),
}

/// Which accepted event sources an operation may observe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VisibilityPolicy {
    /// Admit matching events from any source.
    Any,
    /// Admit matching events from these relays and from local acceptance.
    Only(Arc<BTreeSet<RelayUrl>>),
    /// Admit only locally accepted matching events.
    LocalOnly,
}

/// Partial operation context.
///
/// Builder methods consume and return the scope. Composing an inner scope over
/// an outer one replaces only axes explicitly set by the inner scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    account: Option<PublicKey>,
    cache: Option<CachePolicy>,
    network: Option<NetworkPolicy>,
    visibility: Option<VisibilityPolicy>,
}

impl Scope {
    /// Creates a partial scope with every axis unset.
    pub const fn new() -> Self {
        Self {
            account: None,
            cache: None,
            network: None,
            visibility: None,
        }
    }

    /// Sets the account axis.
    pub fn account(mut self, account: PublicKey) -> Self {
        self.account = Some(account);
        self
    }

    /// Sets the cache axis explicitly.
    pub fn cache(mut self, policy: CachePolicy) -> Self {
        self.cache = Some(policy);
        self
    }

    /// Sets the network-acquisition axis explicitly.
    pub fn network(mut self, policy: NetworkPolicy) -> Self {
        self.network = Some(policy);
        self
    }

    /// Sets the source-visibility axis explicitly.
    pub fn visibility(mut self, policy: VisibilityPolicy) -> Self {
        self.visibility = Some(policy);
        self
    }

    /// Acquires from exactly `relays` without changing visibility.
    pub fn via(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.network(NetworkPolicy::Explicit(relay_set(relays)))
    }

    /// Acquires from exactly `relays` and admits those sources plus local ones.
    pub fn only(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        let relays = relay_set(relays);
        self.network = Some(NetworkPolicy::Explicit(Arc::clone(&relays)));
        self.visibility = Some(VisibilityPolicy::Only(relays));
        self
    }

    /// Disables relay acquisition without changing visibility.
    pub fn no_relays(self) -> Self {
        self.network(NetworkPolicy::Off)
    }

    /// Disables cache participation.
    pub fn no_cache(self) -> Self {
        self.cache(CachePolicy::Skip)
    }

    /// Restricts visibility to locally accepted events without changing acquisition.
    pub fn local_only(self) -> Self {
        self.visibility(VisibilityPolicy::LocalOnly)
    }

    /// Composes `inner` over this outer scope.
    pub fn merge(&self, inner: &Self) -> Self {
        Self {
            account: inner.account.or(self.account),
            cache: inner.cache.or(self.cache),
            network: inner.network.clone().or_else(|| self.network.clone()),
            visibility: inner.visibility.clone().or_else(|| self.visibility.clone()),
        }
    }

    /// Resolves unset axes against the root defaults.
    pub fn resolve(&self) -> ResolvedScope {
        ResolvedScope {
            account: self.account,
            cache: self.cache.unwrap_or(CachePolicy::Use),
            network: self.network.clone().unwrap_or(NetworkPolicy::Routed),
            visibility: self.visibility.clone().unwrap_or(VisibilityPolicy::Any),
        }
    }

    /// Returns the partial account setting.
    pub fn account_setting(&self) -> Option<&PublicKey> {
        self.account.as_ref()
    }

    /// Returns the partial cache setting.
    pub const fn cache_setting(&self) -> Option<&CachePolicy> {
        self.cache.as_ref()
    }

    /// Returns the partial network setting.
    pub const fn network_setting(&self) -> Option<&NetworkPolicy> {
        self.network.as_ref()
    }

    /// Returns the partial visibility setting.
    pub const fn visibility_setting(&self) -> Option<&VisibilityPolicy> {
        self.visibility.as_ref()
    }
}

/// A coherent scope snapshot with every policy axis resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedScope {
    account: Option<PublicKey>,
    cache: CachePolicy,
    network: NetworkPolicy,
    visibility: VisibilityPolicy,
}

impl Default for ResolvedScope {
    fn default() -> Self {
        Scope::new().resolve()
    }
}

impl ResolvedScope {
    /// Returns the explicitly selected account, if any.
    pub fn account(&self) -> Option<&PublicKey> {
        self.account.as_ref()
    }

    /// Returns the resolved cache policy.
    pub const fn cache(&self) -> &CachePolicy {
        &self.cache
    }

    /// Returns the resolved network policy.
    pub const fn network(&self) -> &NetworkPolicy {
        &self.network
    }

    /// Returns the resolved visibility policy.
    pub const fn visibility(&self) -> &VisibilityPolicy {
        &self.visibility
    }
}

fn relay_set(relays: impl IntoIterator<Item = RelayUrl>) -> Arc<BTreeSet<RelayUrl>> {
    Arc::new(relays.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use nostr::prelude::Keys;
    use nostr::types::RelayUrl;

    use super::{CachePolicy, NetworkPolicy, Scope, VisibilityPolicy};

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    #[test]
    fn root_defaults_are_use_routed_any_without_account() {
        assert_eq!(Scope::default(), Scope::new());
        let root = Scope::new().resolve();

        assert_eq!(root, Default::default());
        assert_eq!(root.account(), None);
        assert_eq!(root.cache(), &CachePolicy::Use);
        assert_eq!(root.network(), &NetworkPolicy::Routed);
        assert_eq!(root.visibility(), &VisibilityPolicy::Any);
    }

    #[test]
    fn account_constructor_sets_only_account() {
        let account = Keys::generate().public_key();
        let scope = Scope::new().account(account);

        assert_eq!(scope.account_setting(), Some(&account));
        assert_eq!(scope.cache_setting(), None);
        assert_eq!(scope.network_setting(), None);
        assert_eq!(scope.visibility_setting(), None);
    }

    #[test]
    fn cache_constructors_set_only_cache() {
        let use_cache = Scope::new().cache(CachePolicy::Use);
        let skip_cache = Scope::new().no_cache();

        assert_eq!(use_cache.cache_setting(), Some(&CachePolicy::Use));
        assert_eq!(skip_cache.cache_setting(), Some(&CachePolicy::Skip));
        assert_eq!(skip_cache.network_setting(), None);
        assert_eq!(skip_cache.visibility_setting(), None);
    }

    #[test]
    fn network_constructors_set_only_network() {
        let r = relay("r");
        let routed = Scope::new().network(NetworkPolicy::Routed);
        let via = Scope::new().via([r.clone()]);
        let off = Scope::new().no_relays();

        assert_eq!(routed.network_setting(), Some(&NetworkPolicy::Routed));
        assert_eq!(
            via.network_setting(),
            Some(&NetworkPolicy::Explicit(Arc::new(BTreeSet::from([r]))))
        );
        assert_eq!(off.network_setting(), Some(&NetworkPolicy::Off));
        assert_eq!(via.visibility_setting(), None);
    }

    #[test]
    fn visibility_constructors_set_only_visibility() {
        let any = Scope::new().visibility(VisibilityPolicy::Any);
        let local = Scope::new().local_only();

        assert_eq!(any.visibility_setting(), Some(&VisibilityPolicy::Any));
        assert_eq!(
            local.visibility_setting(),
            Some(&VisibilityPolicy::LocalOnly)
        );
        assert_eq!(local.network_setting(), None);
    }

    #[test]
    fn only_sets_matching_network_and_visibility_relay_sets() {
        let relays = BTreeSet::from([relay("r"), relay("s")]);
        let scope = Scope::new().only(relays.iter().cloned());

        assert_eq!(
            scope.network_setting(),
            Some(&NetworkPolicy::Explicit(Arc::new(relays.clone())))
        );
        assert_eq!(
            scope.visibility_setting(),
            Some(&VisibilityPolicy::Only(Arc::new(relays)))
        );
    }

    #[test]
    fn three_level_merge_is_inner_over_outer_per_axis() {
        let alice = Keys::generate().public_key();
        let bob = Keys::generate().public_key();
        let r = relay("r");
        let outer = Scope::new().account(alice).no_cache().only([r.clone()]);
        let middle = Scope::new().cache(CachePolicy::Use).local_only();
        let inner = Scope::new().account(bob).no_relays();

        let merged = outer.merge(&middle).merge(&inner);

        assert_eq!(merged.account_setting(), Some(&bob));
        assert_eq!(merged.cache_setting(), Some(&CachePolicy::Use));
        assert_eq!(merged.network_setting(), Some(&NetworkPolicy::Off));
        assert_eq!(
            merged.visibility_setting(),
            Some(&VisibilityPolicy::LocalOnly)
        );
        assert_eq!(
            outer.network_setting(),
            Some(&NetworkPolicy::Explicit(Arc::new(BTreeSet::from([r]))))
        );
    }

    #[test]
    fn helper_narrows_network_without_mutating_the_caller_scope() {
        let bob = Keys::generate().public_key();
        let caller = Scope::new().account(bob);

        let helper = caller.merge(&Scope::new().via([relay("r")]));

        assert_eq!(helper.account_setting(), Some(&bob));
        assert!(matches!(
            helper.network_setting(),
            Some(NetworkPolicy::Explicit(_))
        ));
        assert_eq!(caller.account_setting(), Some(&bob));
        assert_eq!(caller.network_setting(), None);
    }

    #[test]
    fn empty_explicit_relay_sets_remain_explicit() {
        let via = Scope::new().via([]);
        let only = Scope::new().only([]);
        let empty = Arc::new(BTreeSet::new());

        assert_eq!(
            via.network_setting(),
            Some(&NetworkPolicy::Explicit(Arc::clone(&empty)))
        );
        assert_eq!(via.visibility_setting(), None);
        assert_eq!(
            only.network_setting(),
            Some(&NetworkPolicy::Explicit(Arc::clone(&empty)))
        );
        assert_eq!(
            only.visibility_setting(),
            Some(&VisibilityPolicy::Only(empty))
        );
    }

    #[test]
    fn network_and_visibility_are_independent_axes() {
        let hosts = BTreeSet::from([relay("host")]);
        let offline_hosts = Scope::new().only(hosts.iter().cloned()).no_relays();
        let routed_local = Scope::new().local_only();
        let via_any = Scope::new().via([relay("r")]).resolve();

        assert_eq!(offline_hosts.network_setting(), Some(&NetworkPolicy::Off));
        assert_eq!(
            offline_hosts.visibility_setting(),
            Some(&VisibilityPolicy::Only(Arc::new(hosts)))
        );
        assert_eq!(routed_local.network_setting(), None);
        assert_eq!(
            routed_local.visibility_setting(),
            Some(&VisibilityPolicy::LocalOnly)
        );
        assert!(matches!(via_any.network(), NetworkPolicy::Explicit(_)));
        assert_eq!(via_any.visibility(), &VisibilityPolicy::Any);
    }
}
