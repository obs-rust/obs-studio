//! The public source constructors of
//! `libobs/obs-source-public-constructors.c.h`: `obs_source_create()`,
//! `obs_source_create_private()`, `obs_source_create_canvas()`,
//! `obs_source_create_private_with_canvas()` and
//! `obs_source_create_set_last_ver()`.
//!
//! Each one makes exactly one call to the hidden
//! `obs_source_create_internal_entry()` (the Rust
//! [`source_create_internal`](crate::source_create_internal) behind its C
//! wrapper) and returns what it returns. They differ only in the arguments
//! they pass: whether the caller's UUID, hotkey data and canvas reach it,
//! the privacy, and the stored version (`LIBOBS_API_VER`, read at compile
//! time from `libobs/obs-config.h`, except for the load path).

pub use obs_core::version::LIBOBS_API_VER;

/// The arguments of one `obs_source_create_internal_entry()` call, in its
/// order. `Default` of each handle type is NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreateInternalArgs<S, D, C> {
    /// The type id.
    pub id: S,
    /// The name.
    pub name: S,
    /// The UUID; NULL for a new source.
    pub uuid: S,
    /// The settings.
    pub settings: D,
    /// The saved hotkey data; NULL for a private source.
    pub hotkey_data: D,
    /// Whether the source is private.
    pub private: bool,
    /// The libobs version the source was last saved with.
    pub last_obs_ver: u32,
    /// The canvas; NULL for the main canvas fallback.
    pub canvas: C,
}

/// The one call every constructor makes.
pub trait SourcePublicConstructors {
    /// A C string handle (NULL allowed).
    type Str: Copy + Default;
    /// An `obs_data_t` handle (NULL allowed).
    type Data: Copy + Default;
    /// An `obs_canvas_t` handle (NULL allowed).
    type Canvas: Copy + Default;
    /// The created source (NULL on failure).
    type Source;

    /// `obs_source_create_internal_entry()`.
    fn create_internal(
        &mut self,
        args: CreateInternalArgs<Self::Str, Self::Data, Self::Canvas>,
    ) -> Self::Source;
}

/// `obs_source_create()`: a public source on the main canvas.
pub fn create<H: SourcePublicConstructors>(
    host: &mut H,
    id: H::Str,
    name: H::Str,
    settings: H::Data,
    hotkey_data: H::Data,
) -> H::Source {
    create_set_last_ver(
        host,
        H::Canvas::default(),
        id,
        name,
        H::Str::default(),
        settings,
        hotkey_data,
        LIBOBS_API_VER,
        false,
    )
}

/// `obs_source_create_private()`: a private source on the main canvas, with
/// no hotkey data.
pub fn create_private<H: SourcePublicConstructors>(
    host: &mut H,
    id: H::Str,
    name: H::Str,
    settings: H::Data,
) -> H::Source {
    create_set_last_ver(
        host,
        H::Canvas::default(),
        id,
        name,
        H::Str::default(),
        settings,
        H::Data::default(),
        LIBOBS_API_VER,
        true,
    )
}

/// `obs_source_create_canvas()`: a public source on the caller's canvas.
pub fn create_canvas<H: SourcePublicConstructors>(
    host: &mut H,
    canvas: H::Canvas,
    id: H::Str,
    name: H::Str,
    settings: H::Data,
    hotkey_data: H::Data,
) -> H::Source {
    create_set_last_ver(
        host,
        canvas,
        id,
        name,
        H::Str::default(),
        settings,
        hotkey_data,
        LIBOBS_API_VER,
        false,
    )
}

/// `obs_source_create_private_with_canvas()`: a private source on the
/// caller's canvas, with no hotkey data.
pub fn create_private_with_canvas<H: SourcePublicConstructors>(
    host: &mut H,
    canvas: H::Canvas,
    id: H::Str,
    name: H::Str,
    settings: H::Data,
) -> H::Source {
    create_set_last_ver(
        host,
        canvas,
        id,
        name,
        H::Str::default(),
        settings,
        H::Data::default(),
        LIBOBS_API_VER,
        true,
    )
}

/// `obs_source_create_set_last_ver()`: the load path, every argument passed
/// through as given.
#[expect(clippy::too_many_arguments, reason = "the C signature")]
pub fn create_set_last_ver<H: SourcePublicConstructors>(
    host: &mut H,
    canvas: H::Canvas,
    id: H::Str,
    name: H::Str,
    uuid: H::Str,
    settings: H::Data,
    hotkey_data: H::Data,
    last_obs_ver: u32,
    is_private: bool,
) -> H::Source {
    host.create_internal(CreateInternalArgs {
        id,
        name,
        uuid,
        settings,
        hotkey_data,
        private: is_private,
        last_obs_ver,
        canvas,
    })
}
