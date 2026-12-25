//! Which captured frame each video tick draws (`frame-pacing.c.h`).

/// `OBS_PW_FRAME_NONE`.
pub const FRAME_NONE: u64 = u64::MAX;
/// `OBS_PW_FRAME_PACER_MAX_FRAMES`: the frames held, with the one being drawn.
pub const MAX_FRAMES: usize = 3;

/// `MAX_QUEUED`: the frames that wait.
const MAX_QUEUED: usize = MAX_FRAMES - 1;
/// `FASTER_FRAMES`: this many frames in three tick intervals mean the source
/// is faster than the output. One that only jitters brings four at most.
const FASTER_FRAMES: usize = 5;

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

/// Frames wait in the order they arrive, and each tick moves on by at most one,
/// so two frames in one interval are drawn on two ticks. When too many wait the
/// oldest is dropped, and with a source that stays faster than the output a new
/// frame replaces the waiting one, so each tick draws the newest (#6567).
impl FramePacer {
    /// `pop_oldest`. A frame has to wait.
    fn pop_oldest(&mut self) -> u64 {
        let frame = self.queue[0];
        self.queue.copy_within(1..self.queued, 0);
        self.queued -= 1;
        frame
    }

    /// `obs_pw_frame_pacer_init`.
    pub fn new() -> Self {
        Self {
            queue: [FRAME_NONE; MAX_FRAMES],
            queued: 0,
            shown: FRAME_NONE,
            pushes: 0,
            recent_pushes: [0; 2],
        }
    }

    /// A frame arrived. Returns a frame the pacer no longer needs, or
    /// [`FRAME_NONE`].
    pub fn push(&mut self, frame: u64) -> u64 {
        let [last, before] = self.recent_pushes;
        self.pushes += 1;
        let faster = self.pushes + last + before >= FASTER_FRAMES;
        let released = if self.queued == MAX_QUEUED || (faster && self.queued > 0) {
            self.pop_oldest()
        } else {
            FRAME_NONE
        };
        self.queue[self.queued] = frame;
        self.queued += 1;
        released
    }

    /// A video tick is about to draw. Returns the frame to draw and a frame
    /// the pacer no longer needs, each [`FRAME_NONE`] if there is none.
    pub fn tick(&mut self) -> (u64, u64) {
        self.recent_pushes = [self.pushes, self.recent_pushes[0]];
        self.pushes = 0;
        if self.queued == 0 {
            return (self.shown, FRAME_NONE);
        }
        let released = self.shown;
        self.shown = self.pop_oldest();
        (self.shown, released)
    }

    /// The stream stops: every held frame, oldest waiting one first, then
    /// [`FRAME_NONE`], and how many there are.
    pub fn flush(&mut self) -> ([u64; MAX_FRAMES + 1], usize) {
        let mut frames = [FRAME_NONE; MAX_FRAMES + 1];
        let mut count = self.queued;
        frames[..count].copy_from_slice(&self.queue[..count]);
        if self.shown != FRAME_NONE {
            frames[count] = self.shown;
            count += 1;
        }
        *self = Self::new();
        (frames, count)
    }
}

impl Default for FramePacer {
    fn default() -> Self {
        Self::new()
    }
}
