//! Post-load dispatch over the existing live module-list traversal.
use crate::module_lists::Lists;

/// External host hook and optional plugin callbacks, without private C layouts.
pub trait PostLoad: Lists {
    type Callback;
    fn host(&mut self);
    fn callback(&self, module: Self::Module) -> Option<Self::Callback>;
    /// Runs `module`'s callback while `module` is the loading module, so a
    /// type it registers joins its type list (#5879).
    fn call(&mut self, module: Self::Module, callback: Self::Callback);
}

/// Run the host hook before reading the enabled list, then dispatch in list order.
/// Loaded/state flags do not filter members. Nodes remain live across callbacks.
pub fn post_load<L: PostLoad>(lists: &mut L) {
    lists.host();
    crate::enum_modules::enumerate(lists, |lists, module| {
        if let Some(callback) = lists.callback(module) {
            lists.call(module, callback);
        }
    });
}
