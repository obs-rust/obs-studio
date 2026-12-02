//! GPU metadata queries, independent of native graphics layouts.
use std::ffi::CStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    DriverVersion,
    Renderer,
    Dmem,
    Smem,
}

impl Entry {
    pub const fn name(self) -> &'static str {
        match self {
            Self::DriverVersion => "gs_get_driver_version",
            Self::Renderer => "gs_get_renderer",
            Self::Dmem => "gs_get_gpu_dmem",
            Self::Smem => "gs_get_gpu_smem",
        }
    }

    pub const fn c_name(self) -> &'static CStr {
        match self {
            Self::DriverVersion => c"gs_get_driver_version",
            Self::Renderer => c"gs_get_renderer",
            Self::Dmem => c"gs_get_gpu_dmem",
            Self::Smem => c"gs_get_gpu_smem",
        }
    }
}

/// Native field access and dispatch are reached only with a current context.
/// String values are borrowed identities; their default represents NULL.
pub trait Host {
    type Text: Default;
    type Memory: Default;
    fn has_context(&self) -> bool;
    fn debug(&mut self, entry: Entry);
    fn has_driver_version(&self) -> bool;
    fn driver_version(&mut self) -> Self::Text;
    fn has_renderer(&self) -> bool;
    fn renderer(&mut self) -> Self::Text;
    fn has_dmem(&self) -> bool;
    fn dmem(&mut self) -> Self::Memory;
    fn has_smem(&self) -> bool;
    fn smem(&mut self) -> Self::Memory;
}

/// The backend's borrowed driver-version string, or NULL.
pub fn get_driver_version<H: Host>(host: &mut H) -> H::Text {
    if !host.has_context() {
        host.debug(Entry::DriverVersion);
        return H::Text::default();
    }
    if host.has_driver_version() {
        host.driver_version()
    } else {
        H::Text::default()
    }
}

/// The backend's borrowed renderer string, or NULL.
pub fn get_renderer<H: Host>(host: &mut H) -> H::Text {
    if !host.has_context() {
        host.debug(Entry::Renderer);
        return H::Text::default();
    }
    if host.has_renderer() {
        host.renderer()
    } else {
        H::Text::default()
    }
}

/// The backend's dedicated GPU memory in megabytes, or zero.
pub fn get_gpu_dmem<H: Host>(host: &mut H) -> H::Memory {
    if !host.has_context() {
        host.debug(Entry::Dmem);
        return H::Memory::default();
    }
    if host.has_dmem() {
        host.dmem()
    } else {
        H::Memory::default()
    }
}

/// The backend's shared GPU memory in megabytes, or zero.
pub fn get_gpu_smem<H: Host>(host: &mut H) -> H::Memory {
    if !host.has_context() {
        host.debug(Entry::Smem);
        return H::Memory::default();
    }
    if host.has_smem() {
        host.smem()
    } else {
        H::Memory::default()
    }
}
