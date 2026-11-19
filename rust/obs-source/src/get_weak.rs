//! Acquire a weak handle without retaining or changing the source.

/// Borrowed source and its C-owned weak-reference primitive.
pub trait Source {
    type Handle: Copy;
    fn control(&self) -> Option<Self::Handle>;
    fn weak_addref(&self, weak: Option<Self::Handle>);
}

pub fn get_weak<S: Source>(_source: Option<&S>) -> Option<S::Handle> {
    todo!("source weak acquisition")
}
