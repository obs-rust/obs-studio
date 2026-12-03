//! The platform boundary (obs-rust/obs-studio#323): the only place in this
//! crate that selects on the host.
//!
//! [`RealFiles`] is the file-system behaviour of `output_filename_reserve()`:
//! exclusive create, size and removal, with the Windows UTF-8 to wide
//! conversion. The two allocators the C API returns live with the ABI shims
//! in `src/ffi/`, because only the C boundary uses them.

cfg_select! {
    unix => {
        #[allow(unsafe_code)] // OsStr::from_bytes and the std file calls
        mod unix;
        pub use unix::RealFiles;
    }
    windows => {
        #[allow(unsafe_code)] // the UTF-8 to wide conversion and the std file calls
        mod windows;
        pub use windows::RealFiles;
    }
    _ => {
        mod other;
        pub use other::RealFiles;
    }
}
