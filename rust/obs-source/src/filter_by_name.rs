//! `obs_source_get_filter_by_name()`: the by-name lookup in a source's
//! filter list, used by the scripting wrappers, the properties UI and
//! `get_new_filter_name()`.
use core::ffi::CStr;

/// The public function named in the NULL diagnostics.
pub const GET_FILTER_BY_NAME_FUNCTION: &CStr = c"obs_source_get_filter_by_name";
/// The parameter a NULL source is logged as.
pub const SOURCE_PARAMETER: &CStr = c"source";
/// The parameter a NULL name is logged as.
pub const NAME_PARAMETER: &CStr = c"name";

/// What the lookup reads of a live source's filter list, in the order it
/// asks.
pub trait FilterList {
    /// A filter handle, compared by identity.
    type Filter: Copy;
    /// Takes `filter_mutex`.
    fn lock(&self);
    /// `filters.num`, read now.
    fn count(&self) -> usize;
    /// `filters.array[index]`, read now; `index` is below a count read
    /// under the lock.
    fn filter(&self, index: usize) -> Self::Filter;
    /// `filter->context.name`, read now; `None` is a NULL name, which
    /// never matches.
    fn name(&self, filter: Self::Filter) -> Option<&CStr>;
    /// `obs_source_get_ref(filter)`: the filter with a new reference, or
    /// `None` when it has none to give.
    fn get_ref(&self, filter: Self::Filter) -> Option<Self::Filter>;
    /// Releases `filter_mutex`.
    fn unlock(&self);
}

/// `None` is a NULL source, logged as ([`GET_FILTER_BY_NAME_FUNCTION`],
/// [`SOURCE_PARAMETER`]); then a `None` name is logged as
/// ([`GET_FILTER_BY_NAME_FUNCTION`], [`NAME_PARAMETER`]). Otherwise, under
/// the lock, the list is walked from the first filter with the name
/// compared at every entry, and the first match gets a new reference and
/// ends the walk.
///
/// The C compares the stored name with `strcmp()`, which crashes on a NULL
/// one; the port never matches a NULL name (the documented difference).
pub fn get_filter_by_name<L: FilterList>(
    source: Option<&L>,
    name: Option<&CStr>,
    log: impl FnOnce(&'static CStr, &'static CStr),
) -> Option<L::Filter> {
    let Some(source) = source else {
        log(GET_FILTER_BY_NAME_FUNCTION, SOURCE_PARAMETER);
        return None;
    };
    let Some(name) = name else {
        log(GET_FILTER_BY_NAME_FUNCTION, NAME_PARAMETER);
        return None;
    };
    source.lock();
    let mut filter = None;
    let mut index = 0;
    while index < source.count() {
        let cur_filter = source.filter(index);
        if source.name(cur_filter) == Some(name) {
            filter = source.get_ref(cur_filter);
            break;
        }
        index = index.wrapping_add(1);
    }
    source.unlock();
    filter
}
