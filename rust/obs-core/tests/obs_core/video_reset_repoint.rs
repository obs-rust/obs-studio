//! Tier 1: the safe core of `libobs/obs-video-reset-repoint.c.h` (#6468).
//!
//! A recording [`Fake`] poses as the core's mix list, canvas hash, output and
//! encoder lists: it logs every lock, walk, read, write and reference in
//! order, and answers each unbound or starting query from the test's script.
//! That pins the C's control flow where it is easy to get wrong: the canvas
//! walk that only references a canvas whose own mix video was collected, the
//! no-op re-point when nothing was freed, the first matching record winning,
//! the encoder references taken under the list lock and shut down outside it,
//! and the released references of every path.

use obs_core::video_reset_repoint::{
    FreedVideo, UnboundEncoder, Videos, collect_mix_videos, outputs_starting, rebind_encoders,
    release_freed_videos, repoint_outputs, reset_canvas, unbind_encoders,
};

// Handles are dense numbers: videos from 11, canvases from 1, outputs from
// 101 and encoders from 201. Zero is the C's NULL and never a handle.
const NO_VIDEO: u32 = 0;

/// One call the core made, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    MixesLock,
    MixesUnlock,
    Mix(usize),
    CanvasesLock,
    CanvasesUnlock,
    CanvasMixVideo(u32),
    CanvasRef(u32),
    CanvasVideo(u32),
    CanvasRelease(u32),
    OutputsLock,
    OutputsUnlock,
    Output(u32),
    SetOutputVideo(u32, u32),
    OutputStarting(u32),
    EncodersLock,
    EncodersUnlock,
    Encoder(u32),
    EncoderRef(u32),
    EncoderUnbind(u32, Vec<u32>),
    EncoderRelease(u32),
    EncoderRebind(u32, u32),
    /// The canvas's own video reset, inside [`reset_canvas`].
    Reset,
}

/// A canvas of the hash: the mix video it owns, the video of the mix it gets
/// back after the reset, and the references taken to it.
#[derive(Debug)]
struct Canvas {
    handle: u32,
    mix_video: u32,
    new_video: u32,
    refs: u32,
}

#[derive(Debug)]
struct Output {
    handle: u32,
    video: u32,
    starting: bool,
}

#[derive(Debug)]
struct Encoder {
    handle: u32,
    video: bool,
    /// The video it is bound to; [`NO_VIDEO`] when it is bound to none.
    bound: u32,
    /// Whether a reference can still be taken to it.
    referable: bool,
    refs: u32,
}

/// The core the helpers read and write, as a script.
#[derive(Debug, Default)]
struct Fake {
    mixes: Vec<u32>,
    canvases: Vec<Canvas>,
    outputs: Vec<Output>,
    encoders: Vec<Encoder>,
    calls: Vec<Call>,
}

impl Fake {
    fn canvas(&self, handle: u32) -> &Canvas {
        self.canvases
            .iter()
            .find(|canvas| canvas.handle == handle)
            .expect("a known canvas")
    }

    fn output(&self, handle: u32) -> &Output {
        self.outputs
            .iter()
            .find(|output| output.handle == handle)
            .expect("a known output")
    }

    fn encoder(&self, handle: u32) -> &Encoder {
        self.encoders
            .iter()
            .find(|encoder| encoder.handle == handle)
            .expect("a known encoder")
    }

    fn position<T: HasHandle>(items: &[T], handle: u32) -> Option<usize> {
        items.iter().position(|item| item.handle() == handle)
    }

    fn next<T: HasHandle>(items: &[T], handle: u32) -> Option<u32> {
        Self::position(items, handle)
            .and_then(|index| items.get(index + 1))
            .map(HasHandle::handle)
    }

    fn first<T: HasHandle>(items: &[T]) -> Option<u32> {
        items.first().map(HasHandle::handle)
    }
}

trait HasHandle {
    fn handle(&self) -> u32;
}

impl HasHandle for Canvas {
    fn handle(&self) -> u32 {
        self.handle
    }
}

impl HasHandle for Output {
    fn handle(&self) -> u32 {
        self.handle
    }
}

impl HasHandle for Encoder {
    fn handle(&self) -> u32 {
        self.handle
    }
}

impl Videos for Fake {
    type Handle = u32;

    fn mixes_lock(&mut self) {
        self.calls.push(Call::MixesLock);
    }

    fn mixes_unlock(&mut self) {
        self.calls.push(Call::MixesUnlock);
    }

    fn mix_count(&mut self) -> usize {
        self.mixes.len()
    }

    fn mix_video(&mut self, index: usize) -> Option<u32> {
        self.calls.push(Call::Mix(index));
        (self.mixes[index] != NO_VIDEO).then_some(self.mixes[index])
    }

    fn canvases_lock(&mut self) {
        self.calls.push(Call::CanvasesLock);
    }

    fn canvases_unlock(&mut self) {
        self.calls.push(Call::CanvasesUnlock);
    }

    fn canvas_first(&mut self) -> Option<u32> {
        Self::first(&self.canvases)
    }

    fn canvas_next(&mut self, canvas: u32) -> Option<u32> {
        Self::next(&self.canvases, canvas)
    }

    fn canvas_mix_video(&mut self, canvas: u32) -> Option<u32> {
        self.calls.push(Call::CanvasMixVideo(canvas));
        let mix_video = self.canvas(canvas).mix_video;
        (mix_video != NO_VIDEO).then_some(mix_video)
    }

    fn canvas_ref(&mut self, canvas: u32) -> u32 {
        self.calls.push(Call::CanvasRef(canvas));
        self.canvases
            .iter_mut()
            .find(|entry| entry.handle == canvas)
            .expect("a known canvas")
            .refs += 1;
        canvas
    }

    fn canvas_video(&mut self, canvas: u32) -> Option<u32> {
        self.calls.push(Call::CanvasVideo(canvas));
        let new_video = self.canvas(canvas).new_video;
        (new_video != NO_VIDEO).then_some(new_video)
    }

    fn canvas_release(&mut self, canvas: Option<u32>) {
        self.calls
            .push(Call::CanvasRelease(canvas.unwrap_or(NO_VIDEO)));
        if let Some(canvas) = canvas {
            self.canvases
                .iter_mut()
                .find(|entry| entry.handle == canvas)
                .expect("a known canvas")
                .refs -= 1;
        }
    }

    fn outputs_lock(&mut self) {
        self.calls.push(Call::OutputsLock);
    }

    fn outputs_unlock(&mut self) {
        self.calls.push(Call::OutputsUnlock);
    }

    fn output_first(&mut self) -> Option<u32> {
        Self::first(&self.outputs)
    }

    fn output_next(&mut self, output: u32) -> Option<u32> {
        Self::next(&self.outputs, output)
    }

    fn output_video(&mut self, output: u32) -> Option<u32> {
        self.calls.push(Call::Output(output));
        let video = self.output(output).video;
        (video != NO_VIDEO).then_some(video)
    }

    fn set_output_video(&mut self, output: u32, video: Option<u32>) {
        let video = video.unwrap_or(NO_VIDEO);
        self.calls.push(Call::SetOutputVideo(output, video));
        self.outputs
            .iter_mut()
            .find(|entry| entry.handle == output)
            .expect("a known output")
            .video = video;
    }

    fn output_starting(&mut self, output: u32) -> bool {
        self.calls.push(Call::OutputStarting(output));
        self.output(output).starting
    }

    fn encoders_lock(&mut self) {
        self.calls.push(Call::EncodersLock);
    }

    fn encoders_unlock(&mut self) {
        self.calls.push(Call::EncodersUnlock);
    }

    fn encoder_first(&mut self) -> Option<u32> {
        Self::first(&self.encoders)
    }

    fn encoder_next(&mut self, encoder: u32) -> Option<u32> {
        Self::next(&self.encoders, encoder)
    }

    fn encoder_is_video(&mut self, encoder: u32) -> bool {
        self.calls.push(Call::Encoder(encoder));
        self.encoder(encoder).video
    }

    fn encoder_ref(&mut self, encoder: u32) -> Option<u32> {
        self.calls.push(Call::EncoderRef(encoder));
        let entry = self
            .encoders
            .iter_mut()
            .find(|entry| entry.handle == encoder)
            .expect("a known encoder");
        if !entry.referable {
            return None;
        }
        entry.refs += 1;
        Some(encoder)
    }

    fn encoder_unbind(&mut self, encoder: u32, videos: &[u32]) -> Option<u32> {
        self.calls
            .push(Call::EncoderUnbind(encoder, videos.to_vec()));
        let bound = self.encoder(encoder).bound;
        (bound != NO_VIDEO).then_some(bound)
    }

    fn encoder_release(&mut self, encoder: u32) {
        self.calls.push(Call::EncoderRelease(encoder));
        self.encoders
            .iter_mut()
            .find(|entry| entry.handle == encoder)
            .expect("a known encoder")
            .refs -= 1;
    }

    fn encoder_rebind(&mut self, encoder: u32, video: Option<u32>) {
        let video = video.unwrap_or(NO_VIDEO);
        self.calls.push(Call::EncoderRebind(encoder, video));
        self.encoders
            .iter_mut()
            .find(|entry| entry.handle == encoder)
            .expect("a known encoder")
            .bound = video;
    }
}

fn canvas(handle: u32, mix_video: u32, new_video: u32) -> Canvas {
    Canvas {
        handle,
        mix_video,
        new_video,
        refs: 0,
    }
}

fn output(handle: u32, video: u32) -> Output {
    Output {
        handle,
        video,
        starting: false,
    }
}

fn encoder(handle: u32, video: bool, bound: u32) -> Encoder {
    Encoder {
        handle,
        video,
        bound,
        referable: true,
        refs: 0,
    }
}

#[test]
fn collect_mix_videos_takes_every_mix_and_the_canvas_that_owns_it() {
    let mut fake = Fake {
        mixes: vec![11, 12, NO_VIDEO, 13],
        canvases: vec![canvas(1, 12, 21), canvas(2, 13, 22)],
        ..Fake::default()
    };

    let freed = collect_mix_videos(&mut fake);

    assert_eq!(
        freed,
        vec![
            FreedVideo {
                video: 11,
                canvas: None
            },
            FreedVideo {
                video: 12,
                canvas: Some(1)
            },
            FreedVideo {
                video: 13,
                canvas: Some(2)
            },
        ]
    );
    assert_eq!(
        fake.calls,
        vec![
            Call::MixesLock,
            Call::Mix(0),
            Call::Mix(1),
            Call::Mix(2),
            Call::Mix(3),
            Call::MixesUnlock,
            Call::CanvasesLock,
            Call::CanvasMixVideo(1),
            Call::CanvasRef(1),
            Call::CanvasMixVideo(2),
            Call::CanvasRef(2),
            Call::CanvasesUnlock,
        ]
    );
    assert_eq!(fake.canvas(1).refs, 1);
    assert_eq!(fake.canvas(2).refs, 1);
}

#[test]
fn a_canvas_without_its_own_mix_takes_no_reference() {
    let mut fake = Fake {
        mixes: vec![11],
        canvases: vec![canvas(1, NO_VIDEO, 21)],
        ..Fake::default()
    };

    let freed = collect_mix_videos(&mut fake);

    assert_eq!(
        freed,
        vec![FreedVideo {
            video: 11,
            canvas: None
        }]
    );
    assert_eq!(
        fake.calls,
        vec![
            Call::MixesLock,
            Call::Mix(0),
            Call::MixesUnlock,
            Call::CanvasesLock,
            Call::CanvasMixVideo(1),
            Call::CanvasesUnlock,
        ]
    );
    assert_eq!(fake.canvas(1).refs, 0);
}

#[test]
fn a_canvas_whose_mix_video_was_not_collected_takes_no_reference() {
    let mut fake = Fake {
        mixes: vec![11],
        canvases: vec![canvas(1, 12, 21)],
        ..Fake::default()
    };

    let freed = collect_mix_videos(&mut fake);

    assert_eq!(
        freed,
        vec![FreedVideo {
            video: 11,
            canvas: None
        }]
    );
    assert_eq!(fake.canvas(1).refs, 0);
}

#[test]
fn a_canvas_with_the_same_mix_video_twice_references_only_the_first_record() {
    let mut fake = Fake {
        mixes: vec![11, 11],
        canvases: vec![canvas(1, 11, 21)],
        ..Fake::default()
    };

    let freed = collect_mix_videos(&mut fake);

    assert_eq!(
        freed,
        vec![
            FreedVideo {
                video: 11,
                canvas: Some(1)
            },
            FreedVideo {
                video: 11,
                canvas: None
            },
        ]
    );
    assert_eq!(fake.canvas(1).refs, 1);
}

#[test]
fn repoint_outputs_moves_matching_outputs_and_clears_views() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, 21)],
        outputs: vec![
            output(101, 11),
            output(102, 12),
            output(103, 99),
            output(104, NO_VIDEO),
        ],
        ..Fake::default()
    };
    let freed = [
        FreedVideo {
            video: 11,
            canvas: Some(1),
        },
        FreedVideo {
            video: 12,
            canvas: None,
        },
    ];

    repoint_outputs(&mut fake, &freed);

    assert_eq!(
        fake.calls,
        vec![
            Call::OutputsLock,
            Call::Output(101),
            Call::CanvasVideo(1),
            Call::SetOutputVideo(101, 21),
            Call::Output(102),
            Call::SetOutputVideo(102, NO_VIDEO),
            Call::Output(103),
            Call::Output(104),
            Call::OutputsUnlock,
        ]
    );
    assert_eq!(fake.output(101).video, 21);
    assert_eq!(fake.output(102).video, NO_VIDEO);
    assert_eq!(fake.output(103).video, 99);
}

#[test]
fn repoint_outputs_touches_nothing_when_no_mix_was_freed() {
    let mut fake = Fake {
        outputs: vec![output(101, 11)],
        ..Fake::default()
    };

    repoint_outputs(&mut fake, &[]);

    assert_eq!(fake.calls, Vec::new());
    assert_eq!(fake.output(101).video, 11);
}

#[test]
fn repoint_outputs_stops_at_the_first_matching_record() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, 21), canvas(2, 11, 22)],
        outputs: vec![output(101, 11)],
        ..Fake::default()
    };
    let freed = [
        FreedVideo {
            video: 11,
            canvas: Some(1),
        },
        FreedVideo {
            video: 11,
            canvas: Some(2),
        },
    ];

    repoint_outputs(&mut fake, &freed);

    assert_eq!(
        fake.calls,
        vec![
            Call::OutputsLock,
            Call::Output(101),
            Call::CanvasVideo(1),
            Call::SetOutputVideo(101, 21),
            Call::OutputsUnlock,
        ]
    );
}

#[test]
fn unbind_encoders_takes_references_under_the_lock_and_unbinds_outside_it() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, 21)],
        encoders: vec![
            encoder(201, true, 11),
            encoder(202, false, 11),
            encoder(203, true, NO_VIDEO),
        ],
        ..Fake::default()
    };
    let freed = [FreedVideo {
        video: 11,
        canvas: Some(1),
    }];

    let unbound = unbind_encoders(&mut fake, &freed);

    assert_eq!(
        unbound,
        vec![UnboundEncoder {
            encoder: 201,
            canvas: Some(1)
        }]
    );
    assert_eq!(
        fake.calls,
        vec![
            Call::EncodersLock,
            Call::Encoder(201),
            Call::EncoderRef(201),
            Call::Encoder(202),
            Call::Encoder(203),
            Call::EncoderRef(203),
            Call::EncodersUnlock,
            Call::EncoderUnbind(201, vec![11]),
            Call::EncoderUnbind(203, vec![11]),
            Call::EncoderRelease(203),
        ]
    );
    // The encoder the reset keeps holds one reference; the one it gave up has
    // its reference released again.
    assert_eq!(fake.encoder(201).refs, 1);
    assert_eq!(fake.encoder(203).refs, 0);
}

#[test]
fn unbind_encoders_releases_every_reference_when_no_mix_was_freed() {
    let mut fake = Fake {
        encoders: vec![encoder(201, true, 11)],
        ..Fake::default()
    };

    let unbound = unbind_encoders(&mut fake, &[]);

    assert_eq!(unbound, Vec::new());
    assert_eq!(
        fake.calls,
        vec![
            Call::EncodersLock,
            Call::Encoder(201),
            Call::EncoderRef(201),
            Call::EncodersUnlock,
            Call::EncoderRelease(201),
        ]
    );
    assert_eq!(fake.encoder(201).refs, 0);
}

#[test]
fn an_encoder_whose_video_is_not_in_the_freed_list_keeps_no_canvas() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, 21)],
        encoders: vec![encoder(201, true, 12)],
        ..Fake::default()
    };
    let freed = [FreedVideo {
        video: 11,
        canvas: Some(1),
    }];

    let unbound = unbind_encoders(&mut fake, &freed);

    assert_eq!(
        unbound,
        vec![UnboundEncoder {
            encoder: 201,
            canvas: None
        }]
    );
}

#[test]
fn an_encoder_without_a_reference_is_never_unbound() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, 21)],
        encoders: vec![Encoder {
            referable: false,
            ..encoder(201, true, 11)
        }],
        ..Fake::default()
    };
    let freed = [FreedVideo {
        video: 11,
        canvas: Some(1),
    }];

    let unbound = unbind_encoders(&mut fake, &freed);

    assert_eq!(unbound, Vec::new());
    assert_eq!(
        fake.calls,
        vec![
            Call::EncodersLock,
            Call::Encoder(201),
            Call::EncoderRef(201),
            Call::EncodersUnlock,
        ]
    );
}

#[test]
fn rebind_encoders_binds_each_encoder_to_its_canvas_new_video_and_releases_it() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, 21)],
        encoders: vec![encoder(201, true, NO_VIDEO), encoder(202, true, NO_VIDEO)],
        ..Fake::default()
    };
    let unbound = [
        UnboundEncoder {
            encoder: 201,
            canvas: Some(1),
        },
        UnboundEncoder {
            encoder: 202,
            canvas: None,
        },
    ];
    fake.encoders[0].refs = 1;
    fake.encoders[1].refs = 1;

    rebind_encoders(&mut fake, &unbound);

    assert_eq!(
        fake.calls,
        vec![
            Call::CanvasVideo(1),
            Call::EncoderRebind(201, 21),
            Call::EncoderRelease(201),
            Call::EncoderRebind(202, NO_VIDEO),
            Call::EncoderRelease(202),
        ]
    );
    assert_eq!(fake.encoder(201).bound, 21);
    assert_eq!(fake.encoder(201).refs, 0);
    assert_eq!(fake.encoder(202).refs, 0);
}

#[test]
fn outputs_starting_stops_at_the_first_starting_output() {
    let mut fake = Fake {
        outputs: vec![
            output(101, NO_VIDEO),
            output(102, NO_VIDEO),
            output(103, NO_VIDEO),
        ],
        ..Fake::default()
    };
    fake.outputs[1].starting = true;

    assert!(outputs_starting(&mut fake));

    // The walk reads no video field: only the starting query is asked.
    assert_eq!(
        fake.calls,
        vec![
            Call::OutputsLock,
            Call::OutputStarting(101),
            Call::OutputStarting(102),
            Call::OutputsUnlock,
        ]
    );
}

#[test]
fn outputs_starting_is_false_when_every_output_runs() {
    let mut fake = Fake {
        outputs: vec![output(101, NO_VIDEO), output(102, NO_VIDEO)],
        ..Fake::default()
    };

    assert!(!outputs_starting(&mut fake));

    assert_eq!(
        fake.calls,
        vec![
            Call::OutputsLock,
            Call::OutputStarting(101),
            Call::OutputStarting(102),
            Call::OutputsUnlock,
        ]
    );
}

#[test]
fn outputs_starting_is_false_without_an_output() {
    let mut fake = Fake::default();

    assert!(!outputs_starting(&mut fake));

    assert_eq!(fake.calls, vec![Call::OutputsLock, Call::OutputsUnlock]);
}

#[test]
fn release_freed_videos_releases_every_canvas_including_none() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, 21)],
        ..Fake::default()
    };
    fake.canvases[0].refs = 1;
    let freed = [
        FreedVideo {
            video: 11,
            canvas: Some(1),
        },
        FreedVideo {
            video: 12,
            canvas: None,
        },
    ];

    release_freed_videos(&mut fake, &freed);

    assert_eq!(
        fake.calls,
        vec![Call::CanvasRelease(1), Call::CanvasRelease(NO_VIDEO)]
    );
    assert_eq!(fake.canvas(1).refs, 0);
}

/// The reset a test passes to [`reset_canvas`]: logs itself and answers
/// `result`.
fn logged_reset(result: bool) -> impl FnOnce(&mut Fake) -> bool {
    move |fake: &mut Fake| {
        fake.calls.push(Call::Reset);
        result
    }
}

#[test]
fn reset_canvas_moves_the_idle_outputs_and_encoders_to_the_new_mix() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, 21)],
        outputs: vec![output(101, 11), output(102, 12)],
        encoders: vec![encoder(201, true, 11), encoder(202, true, NO_VIDEO)],
        ..Fake::default()
    };

    assert!(reset_canvas(&mut fake, 1, logged_reset(true)));

    assert_eq!(
        fake.calls,
        vec![
            Call::CanvasMixVideo(1),
            Call::CanvasRef(1),
            Call::EncodersLock,
            Call::Encoder(201),
            Call::EncoderRef(201),
            Call::Encoder(202),
            Call::EncoderRef(202),
            Call::EncodersUnlock,
            Call::EncoderUnbind(201, vec![11]),
            Call::EncoderUnbind(202, vec![11]),
            Call::EncoderRelease(202),
            Call::Reset,
            Call::OutputsLock,
            Call::Output(101),
            Call::CanvasVideo(1),
            Call::SetOutputVideo(101, 21),
            Call::Output(102),
            Call::OutputsUnlock,
            Call::CanvasVideo(1),
            Call::EncoderRebind(201, 21),
            Call::EncoderRelease(201),
            Call::CanvasRelease(1),
        ]
    );
    assert_eq!(fake.output(101).video, 21);
    assert_eq!(fake.output(102).video, 12);
    assert_eq!(fake.encoder(201).bound, 21);
    assert_eq!(fake.encoder(202).bound, NO_VIDEO);
    assert_eq!(fake.canvas(1).refs, 0);
    assert_eq!(fake.encoder(201).refs, 0);
    assert_eq!(fake.encoder(202).refs, 0);
}

#[test]
fn reset_canvas_without_a_mix_only_resets() {
    let mut fake = Fake {
        canvases: vec![canvas(1, NO_VIDEO, 21)],
        outputs: vec![output(101, 11)],
        encoders: vec![encoder(201, true, 11)],
        ..Fake::default()
    };

    assert!(!reset_canvas(&mut fake, 1, logged_reset(false)));

    assert_eq!(fake.calls, vec![Call::CanvasMixVideo(1), Call::Reset]);
    assert_eq!(fake.output(101).video, 11);
    assert_eq!(fake.canvas(1).refs, 0);
}

#[test]
fn reset_canvas_that_fails_leaves_the_outputs_and_encoders_on_no_video() {
    let mut fake = Fake {
        canvases: vec![canvas(1, 11, NO_VIDEO)],
        outputs: vec![output(101, 11)],
        encoders: vec![encoder(201, true, 11)],
        ..Fake::default()
    };

    assert!(!reset_canvas(&mut fake, 1, logged_reset(false)));

    assert_eq!(fake.output(101).video, NO_VIDEO);
    assert_eq!(fake.encoder(201).bound, NO_VIDEO);
    assert_eq!(fake.canvas(1).refs, 0);
    assert_eq!(fake.encoder(201).refs, 0);
}
