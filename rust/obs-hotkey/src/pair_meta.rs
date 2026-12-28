//! Paired metadata updates through the existing single-hotkey setters.

/// The metadata field selected by a paired update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Description,
}

/// Registry-owned pair tokens and values, used under the registry lock.
pub trait Registry {
    type Pair;
    type Value: Copy;
    /// Take the registry lock (recursive); false when there is no core.
    fn lock(&mut self) -> bool;
    /// Give back the lock of a successful [`Registry::lock`].
    fn unlock(&mut self);
    fn find(&mut self, id: usize) -> Option<Self::Pair>;
    fn hotkey_id(&self, pair: &Self::Pair, half: usize) -> usize;
    fn set(&mut self, id: usize, value: Self::Value, field: Field);
}

/// Update half zero before half one, reading each ID immediately before its setter.
/// The registry lock is held from the lookup through both setters (#7945).
pub fn set<R: Registry>(registry: &mut R, id: usize, values: [R::Value; 2], field: Field) {
    if !registry.lock() {
        return;
    }
    if let Some(pair) = registry.find(id) {
        for (half, value) in values.into_iter().enumerate() {
            let hotkey = registry.hotkey_id(&pair, half);
            registry.set(hotkey, value, field);
        }
    }
    registry.unlock();
}
