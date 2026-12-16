//! The platform boundary (obs-rust/obs-studio#323): the only place in this
//! crate that selects on the host. Each OS child provides `HOST` (which
//! candidate list [`crate::default_candidates`] uses) and `SystemLoader`, the
//! real [`crate::DynLoader`]. `unsafe` (opening a library and calling a
//! resolved symbol) is allowed only in these children.

cfg_select! {
    target_os = "macos" => {
        mod macos;
        pub(crate) use macos::HOST;
        pub use macos::SystemLoader;
    }
    unix => {
        #[allow(unsafe_code)] // dlopen via libloading and calling resolved symbols
        mod unix;
        pub(crate) use unix::HOST;
        pub use unix::SystemLoader;
    }
    windows => {
        #[allow(unsafe_code)] // LoadLibraryExW via libloading and calling resolved symbols
        mod windows;
        pub(crate) use windows::HOST;
        pub use windows::SystemLoader;
    }
    _ => {
        mod macos;
        pub(crate) use macos::HOST;
        pub use macos::SystemLoader;
    }
}
