//! Context hotkey teardown: pair unregistration and the release of a
//! context's hotkeys, pairs and saved hotkey data. Storage stays in C.

/// Operations on the hotkey registry and one context. Every call except
/// `lock` runs with the recursive registry lock held.
pub trait Registry {
    /// A context, borrowed for the whole release.
    type Context: Copy;
    /// A pair, borrowed from the registry until `free_pair`.
    type Pair: Copy;
    /// Take the registry lock; false when there is no core.
    fn lock(&mut self) -> bool;
    /// Release the registry lock.
    fn unlock(&mut self);
    /// Remove one hotkey (the already ported single remover).
    fn unregister(&mut self, id: usize);
    /// Next pair identifier the registry will hand out.
    fn next_pair_id(&self) -> usize;
    /// Find a registered pair.
    fn find_pair(&mut self, id: usize) -> Option<Self::Pair>;
    /// One of the pair's two hotkey identifiers, read at the point of use.
    fn pair_member(&self, pair: Self::Pair, index: usize) -> usize;
    /// Remove the pair's hash entry, leaving it allocated.
    fn remove_pair(&mut self, pair: Self::Pair);
    /// Free the detached pair.
    fn free_pair(&mut self, pair: Self::Pair);
    /// Number of hotkey ids the context registered.
    fn hotkey_count(&self, context: Self::Context) -> usize;
    /// The context's hotkey id at `index`.
    fn hotkey_at(&self, context: Self::Context, index: usize) -> usize;
    /// Free the context's hotkey id array.
    fn free_hotkeys(&mut self, context: Self::Context);
    /// Number of pair ids the context registered.
    fn pair_count(&self, context: Self::Context) -> usize;
    /// The context's pair id at `index`.
    fn pair_at(&self, context: Self::Context, index: usize) -> usize;
    /// Free the context's pair id array.
    fn free_pairs(&mut self, context: Self::Context);
    /// Release the context's saved hotkey data.
    fn release_data(&mut self, context: Self::Context);
}

/// Unregister both halves of a pair, then remove and free it. Future and
/// already removed identifiers do nothing. The caller holds the lock.
pub fn unregister_pair<R: Registry>(registry: &mut R, id: usize) {
    if id >= registry.next_pair_id() {
        return;
    }
    let Some(pair) = registry.find_pair(id) else {
        return;
    };
    let first = registry.pair_member(pair, 0);
    registry.unregister(first);
    let second = registry.pair_member(pair, 1);
    registry.unregister(second);
    registry.remove_pair(pair);
    registry.free_pair(pair);
}

/// Unregister every hotkey, then every pair, the context registered, free
/// both id arrays and release its saved hotkey data, under the registry
/// lock. Without a core nothing happens, not even the frees.
pub fn release<R: Registry>(registry: &mut R, context: R::Context) {
    if !registry.lock() {
        return;
    }
    // The count is read again on each pass, as the C loop does.
    let mut index = 0;
    while index < registry.hotkey_count(context) {
        let id = registry.hotkey_at(context, index);
        registry.unregister(id);
        index += 1;
    }
    registry.free_hotkeys(context);

    let mut index = 0;
    while index < registry.pair_count(context) {
        let id = registry.pair_at(context, index);
        unregister_pair(registry, id);
        index += 1;
    }
    registry.free_pairs(context);

    registry.release_data(context);
    registry.unlock();
}
