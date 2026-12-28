//! Forward filter serialization, with storage and locking supplied by the host.

/// Operations on a live source and its owned serialization objects.
pub trait Backend {
    /// An independently owned backup array.
    type Array;
    /// A strong reference to a filter.
    type Filter;
    /// A temporary reference to a saved filter.
    type Saved;
    /// Create the result before taking the filter lock.
    fn create_array(&mut self) -> Self::Array;
    /// Enter the source's recursive filter mutex.
    fn lock(&mut self);
    /// Read the current list length while locked.
    fn count(&self) -> usize;
    /// Take a reference to the filter at this index while locked; `None` when
    /// the filter is already being destroyed.
    fn get_ref(&mut self, index: usize) -> Option<Self::Filter>;
    /// Leave the source's filter mutex.
    fn unlock(&mut self);
    /// Serialize a filter, not locked: this runs plugin code.
    fn save(&mut self, filter: &Self::Filter) -> Self::Saved;
    /// Append and retain the saved object in the array.
    fn push(&mut self, array: &mut Self::Array, saved: &Self::Saved);
    /// Release the serializer's temporary reference.
    fn release(&mut self, saved: Self::Saved);
    /// Release the filter, not locked: this can be its last reference.
    fn release_filter(&mut self, filter: Self::Filter);
}

/// Reject an absent source; otherwise save the filters that are on the list
/// now, in forward list order. What happens to the list while they are saved
/// does not change the result.
///
/// The saves run without the lock. A save calls plugin code, which can wait for
/// a thread that needs the lock: a script's save waits for the script, which
/// can wait for the graphics thread, which waits for the lock (#7921).
pub fn backup<B: Backend>(
    source: Option<&mut B>,
    log: impl FnOnce(&'static str),
) -> Option<B::Array> {
    let Some(source) = source else {
        log("obs_source_backup_filters: Null 'source' parameter");
        return None;
    };
    let mut array = source.create_array();
    source.lock();
    let mut filters = Vec::with_capacity(source.count());
    for index in 0..source.count() {
        filters.extend(source.get_ref(index));
    }
    source.unlock();
    for filter in filters {
        let saved = source.save(&filter);
        source.push(&mut array, &saved);
        source.release(saved);
        source.release_filter(filter);
    }
    Some(array)
}
