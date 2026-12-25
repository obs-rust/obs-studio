//! Which captured frame each video tick draws (`frame-pacing.c.h`).

/// `OBS_PW_FRAME_NONE`.
pub const FRAME_NONE: u64 = u64::MAX;
/// `OBS_PW_FRAME_PACER_MAX_FRAMES`: the frames held, with the one being drawn.
pub const MAX_FRAMES: usize = 3;

/// `struct obs_pw_frame_pacer`, which the C owns.
#[repr(C)]
#[derive(Clone, Debug)]
pub struct FramePacer {
    pub queue: [u64; MAX_FRAMES],
    pub queued: usize,
    pub shown: u64,
    pub pushes: usize,
    pub recent_pushes: [usize; 2],
}

impl FramePacer {
    /// `obs_pw_frame_pacer_init`.
    pub fn new() -> Self {
        todo!("port obs_pw_frame_pacer_init (#7694)")
    }

    /// A frame arrived. Returns a frame the pacer no longer needs, or
    /// [`FRAME_NONE`].
    pub fn push(&mut self, frame: u64) -> u64 {
        let _ = frame;
        todo!("port obs_pw_frame_pacer_push (#7694)")
    }

    /// A video tick is about to draw. Returns the frame to draw and a frame
    /// the pacer no longer needs, each [`FRAME_NONE`] if there is none.
    pub fn tick(&mut self) -> (u64, u64) {
        todo!("port obs_pw_frame_pacer_tick (#7694)")
    }

    /// The stream stops: every held frame, oldest waiting one first, then
    /// [`FRAME_NONE`], and how many there are.
    pub fn flush(&mut self) -> ([u64; MAX_FRAMES + 1], usize) {
        todo!("port obs_pw_frame_pacer_flush (#7694)")
    }
}

impl Default for FramePacer {
    fn default() -> Self {
        Self::new()
    }
}
