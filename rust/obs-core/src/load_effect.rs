//! `obs_load_effect()` (#6414): load an effect file into a cached slot once.
//!
//! The rule is the safe core's: an empty slot is filled by finding the file,
//! creating the effect from what was found and storing it, then freeing the
//! found name; a full slot asks nothing. The slot is read again for the
//! result. Finding, creating, storing and freeing are the host's.

/// What loading an effect asks of the host, in the original's order.
pub trait EffectLoader {
    /// The found file name (`obs_find_data_file()`'s result, maybe NULL).
    type Name;
    /// A created effect.
    type Effect;
    /// Read the slot (`*effect`).
    fn slot(&mut self) -> Option<Self::Effect>;
    /// Find the effect file (`obs_find_data_file(file)`).
    fn find(&mut self) -> Self::Name;
    /// Create the effect from the found name
    /// (`gs_effect_create_from_file(filename, NULL)`).
    fn create(&mut self, name: &Self::Name) -> Option<Self::Effect>;
    /// Store the created effect, or none, in the slot.
    fn store(&mut self, effect: Option<Self::Effect>);
    /// Free the found name (`bfree(filename)`), whatever find returned.
    fn free(&mut self, name: Self::Name);
}

/// Fill an empty slot once and return the slot's effect.
pub fn load_effect<L: EffectLoader>(loader: &mut L) -> Option<L::Effect> {
    if loader.slot().is_none() {
        let name = loader.find();
        let effect = loader.create(&name);
        loader.store(effect);
        loader.free(name);
    }
    loader.slot()
}
