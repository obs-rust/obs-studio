//! The noise gate's sample loop (`noise_gate_filter_audio` in
//! `plugins/obs-filters/noise-gate-filter.c.h`).

/// The settings, as `noise_gate_update` derives them. Thresholds are linear,
/// rates are per frame, times are in seconds.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub open_threshold: f32,
    pub close_threshold: f32,
    pub decay_rate: f32,
    pub attack_rate: f32,
    pub release_rate: f32,
    pub hold_time: f32,
    pub sample_rate_i: f32,
}

/// What the gate carries from one buffer to the next.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub is_open: bool,
    pub attenuation: f32,
    pub level: f32,
    pub held_time: f32,
}

/// Open and close the gate by the loudest plane of each frame, and scale
/// every plane by its attenuation.
pub fn apply(_planes: &mut [Option<&mut [f32]>], _params: &Params, _state: &mut State) {
    todo!("#7696: the noise gate's sample loop")
}
