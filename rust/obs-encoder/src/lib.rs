//! Encoder state ownership with a thin libobs ABI boundary.
#![deny(unsafe_code)]
pub mod destroy;
pub mod encoder_module;
#[allow(unsafe_code)]
pub mod ffi;
pub mod full_stop;
pub mod get_name;
pub mod gpu_rescale_setup;
pub mod initialize;
pub mod last_error;
pub mod media_getters;
pub mod output_list;
pub mod packet_ownership;
pub mod refcounts;
pub mod set_group;
pub mod shutdown;
pub mod type_info;
pub mod video_tex_active;
pub mod weak_refs;
