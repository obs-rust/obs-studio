//! Registry teardown at shutdown: every hotkey and pair, the bindings and
//! the key translations. Storage stays in C.

/// Operations on the hotkey registry being torn down. No lock is taken:
/// the caller runs after the hotkey thread has stopped.
pub trait Registry {
    /// A registered hotkey.
    type Hotkey: Copy;
    /// A registered pair.
    type Pair: Copy;
    /// The first hotkey in hash order, or none when the hash is empty.
    fn first_hotkey(&mut self) -> Option<Self::Hotkey>;
    /// Remove the hotkey's hash entry, leaving it allocated.
    fn remove_hotkey(&mut self, hotkey: Self::Hotkey);
    /// Free the hotkey's name.
    fn free_name(&mut self, hotkey: Self::Hotkey);
    /// Free the hotkey's description.
    fn free_description(&mut self, hotkey: Self::Hotkey);
    /// Release the hotkey's weak registerer reference.
    fn release_registerer(&mut self, hotkey: Self::Hotkey);
    /// Free the detached hotkey.
    fn free_hotkey(&mut self, hotkey: Self::Hotkey);
    /// The first pair in hash order, or none when the hash is empty.
    fn first_pair(&mut self) -> Option<Self::Pair>;
    /// Remove the pair's hash entry, leaving it allocated.
    fn remove_pair(&mut self, pair: Self::Pair);
    /// Free the detached pair.
    fn free_pair(&mut self, pair: Self::Pair);
    /// Free the bindings array.
    fn free_bindings(&mut self);
    /// Number of key translation slots.
    fn translation_count(&self) -> usize;
    /// Whether the key has a translation.
    fn has_translation(&self, key: usize) -> bool;
    /// Free the key's translation and clear its slot.
    fn clear_translation(&mut self, key: usize);
}

/// Free every hotkey (name, description, registerer reference), then every
/// pair, in hash order, then the bindings, then every set translation. No
/// notification is sent.
pub fn free_all<R: Registry>(_registry: &mut R) {
    // RED stub (#6973): the port follows.
}
