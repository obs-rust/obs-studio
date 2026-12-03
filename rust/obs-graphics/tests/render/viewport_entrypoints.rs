//! Tier 1 mirrors test_viewport_stencil_entrypoints.c's viewport, scissor and
//! projection assertions over a model context and a recording device, without
//! FFI or a GPU. The four stencil calls in that test stay in C.
use obs_graphics::viewport_entrypoints::{
    self as viewport, Entry, Host, NOT_IN_CONTEXT, NULL_RECT, Problem,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
}

impl Rect {
    const fn new(x: i32, y: i32, cx: i32, cy: i32) -> Self {
        Self { x, y, cx, cy }
    }
}

/// One device callback; the rect handle is the caller's storage slot, standing
/// for the pointer the C device receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    SetViewport(i32, i32, i32, i32),
    GetViewport(usize),
    SetScissorRect(Option<usize>),
    Ortho([u32; 6]),
    Frustum([u32; 6]),
    ProjectionPush,
    ProjectionPop,
}

fn planes(left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) -> [u32; 6] {
    [
        left.to_bits(),
        right.to_bits(),
        top.to_bits(),
        bottom.to_bits(),
        znear.to_bits(),
        zfar.to_bits(),
    ]
}

#[derive(Default)]
struct Fixture {
    /// The current context's device, or no context.
    device: Option<usize>,
    /// What the recording device reports as its viewport.
    viewport: Rect,
    /// The caller-owned rect storage the handles point at.
    rects: Vec<Rect>,
    events: Vec<(usize, Call)>,
    logs: Vec<String>,
}

impl Fixture {
    /// Hand the caller a fresh rect and return its handle.
    fn rect(&mut self, value: Rect) -> usize {
        self.rects.push(value);
        self.rects.len() - 1
    }

    fn record(&mut self, call: Call) {
        let device = self.device.expect("a device call without a context");
        self.events.push((device, call));
    }

    /// The missing-context line, exactly once, with no device call.
    fn not_in_context(&mut self, entry: Entry) {
        assert_eq!(self.logs, [format!("{}: {NOT_IN_CONTEXT}", entry.name())]);
        assert!(self.events.is_empty());
        self.logs.clear();
    }

    /// gs_get_viewport's NULL-output line, exactly once, with no device call.
    fn null_rect(&mut self) {
        assert_eq!(
            self.logs,
            [format!("{}: {NULL_RECT}", Entry::GetViewport.name())]
        );
        assert!(self.events.is_empty());
        self.logs.clear();
    }

    fn expect_only(&mut self, call: Call) {
        let device = self.device.unwrap();
        assert_eq!(self.events, [(device, call)]);
        assert!(self.logs.is_empty());
        self.events.clear();
    }
}

impl Host for Fixture {
    type Rect = usize;

    fn has_context(&self) -> bool {
        self.device.is_some()
    }

    fn debug(&mut self, entry: Entry, problem: Problem) {
        let reason = match problem {
            Problem::NotInContext => NOT_IN_CONTEXT,
            Problem::NullRect => NULL_RECT,
        };
        self.logs.push(format!("{}: {reason}", entry.name()));
    }

    fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.record(Call::SetViewport(x, y, width, height));
        self.viewport = Rect::new(x, y, width, height);
    }

    fn get_viewport(&mut self, rect: usize) {
        self.record(Call::GetViewport(rect));
        self.rects[rect] = self.viewport;
    }

    fn set_scissor_rect(&mut self, rect: Option<usize>) {
        self.record(Call::SetScissorRect(rect));
    }

    fn ortho(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        self.record(Call::Ortho(planes(left, right, top, bottom, znear, zfar)));
    }

    fn frustum(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        self.record(Call::Frustum(planes(left, right, top, bottom, znear, zfar)));
    }

    fn projection_push(&mut self) {
        self.record(Call::ProjectionPush);
    }

    fn projection_pop(&mut self) {
        self.record(Call::ProjectionPop);
    }
}

const INITIAL_VIEWPORT: Rect = Rect::new(3, 5, 640, 360);

fn fixture() -> Fixture {
    Fixture {
        viewport: INITIAL_VIEWPORT,
        ..Fixture::default()
    }
}

#[test]
fn test_viewport_entrypoints_no_context() {
    // Both an absent and a released context, with every callback installed.
    let mut host = fixture();
    for phase in 0..2 {
        if phase == 1 {
            host.device = Some(0);
            host.device = None;
        }
        assert!(host.device.is_none());

        viewport::set_viewport(&mut host, 1, 2, 3, 4);
        host.not_in_context(Entry::SetViewport);

        // The caller's rect is left as it was.
        let rect = host.rect(Rect::new(-1, -2, -3, -4));
        viewport::get_viewport(&mut host, Some(rect));
        host.not_in_context(Entry::GetViewport);
        assert_eq!(host.rects[rect], Rect::new(-1, -2, -3, -4));

        // The context check comes first: a NULL rect logs only that.
        viewport::get_viewport(&mut host, None);
        host.not_in_context(Entry::GetViewport);

        viewport::set_scissor_rect(&mut host, Some(rect));
        host.not_in_context(Entry::SetScissorRect);
        viewport::set_scissor_rect(&mut host, None);
        host.not_in_context(Entry::SetScissorRect);

        viewport::ortho(&mut host, 0.0, 1.0, 0.0, 1.0, -100.0, 100.0);
        host.not_in_context(Entry::Ortho);
        viewport::frustum(&mut host, -1.0, 1.0, 1.0, -1.0, 0.1, 1000.0);
        host.not_in_context(Entry::Frustum);
        viewport::projection_push(&mut host);
        host.not_in_context(Entry::ProjectionPush);
        viewport::projection_pop(&mut host);
        host.not_in_context(Entry::ProjectionPop);

        // The device's viewport was never touched.
        assert_eq!(host.viewport, INITIAL_VIEWPORT);
    }
}

#[test]
fn test_viewport_entrypoints_null_rect() {
    let mut host = fixture();
    host.device = Some(0);

    // A NULL rect inside a context is ptr_valid's line, and no dispatch.
    let rect = host.rect(Rect::default());
    viewport::get_viewport(&mut host, None);
    host.null_rect();
    assert_eq!(host.rects[rect], Rect::default());

    // A rect inside a context is handed to the device and written.
    viewport::get_viewport(&mut host, Some(rect));
    host.expect_only(Call::GetViewport(rect));
    assert_eq!(host.rects[rect], INITIAL_VIEWPORT);
}

#[test]
fn test_viewport_entrypoints_each_call_dispatches_alone() {
    let mut host = fixture();
    host.device = Some(0);

    let viewports = [
        Rect::new(0, 0, 1920, 1080),
        Rect::new(-16, 32, 0, 0),
        Rect::new(i32::MIN, i32::MAX, -1, i32::MIN),
    ];
    for want in viewports {
        viewport::set_viewport(&mut host, want.x, want.y, want.cx, want.cy);
        // Each argument keeps its position, unvalidated.
        host.expect_only(Call::SetViewport(want.x, want.y, want.cx, want.cy));
    }

    // The getter asks the device each time, into the caller's own rect.
    let rect = host.rect(Rect::default());
    viewport::get_viewport(&mut host, Some(rect));
    host.expect_only(Call::GetViewport(rect));
    assert_eq!(
        host.rects[rect],
        Rect::new(i32::MIN, i32::MAX, -1, i32::MIN)
    );

    // The scissor rect is handed over as the caller's handle, NULL included.
    let scissor = host.rect(Rect::new(11, -12, 13, 14));
    viewport::set_scissor_rect(&mut host, Some(scissor));
    host.expect_only(Call::SetScissorRect(Some(scissor)));
    viewport::set_scissor_rect(&mut host, None);
    host.expect_only(Call::SetScissorRect(None));

    // Bit for bit: signed zero, NaN and infinities pass through unchanged.
    let sets: [[f32; 6]; 3] = [
        [0.0, 1920.0, 0.0, 1080.0, -100.0, 100.0],
        [-1.5, 2.25, 3.0, -4.75, 0.125, 1000.0],
        [-0.0, f32::INFINITY, f32::NEG_INFINITY, 1e-30, 3.4e38, -2.0],
    ];
    for p in sets {
        viewport::ortho(&mut host, p[0], p[1], p[2], p[3], p[4], p[5]);
        host.expect_only(Call::Ortho(planes(p[0], p[1], p[2], p[3], p[4], p[5])));
        viewport::frustum(&mut host, p[0], p[1], p[2], p[3], p[4], p[5]);
        host.expect_only(Call::Frustum(planes(p[0], p[1], p[2], p[3], p[4], p[5])));
    }
    let with_nan = [f32::NAN, 1.0, f32::NAN, 2.0, f32::NAN, 3.0];
    viewport::ortho(
        &mut host,
        with_nan[0],
        with_nan[1],
        with_nan[2],
        with_nan[3],
        with_nan[4],
        with_nan[5],
    );
    host.expect_only(Call::Ortho(planes(
        with_nan[0],
        with_nan[1],
        with_nan[2],
        with_nan[3],
        with_nan[4],
        with_nan[5],
    )));
}

#[test]
fn test_viewport_entrypoints_set_then_get_round_trips() {
    let mut host = fixture();
    host.device = Some(0);

    let want = Rect::new(3, 5, 640, 360);
    viewport::set_viewport(&mut host, want.x, want.y, want.cx, want.cy);
    host.expect_only(Call::SetViewport(want.x, want.y, want.cx, want.cy));

    let rect = host.rect(Rect::default());
    viewport::get_viewport(&mut host, Some(rect));
    host.expect_only(Call::GetViewport(rect));
    assert_eq!(host.rects[rect], want);

    // What the device reports is returned, not what was last set.
    host.viewport = Rect::new(7, 8, 9, 10);
    viewport::get_viewport(&mut host, Some(rect));
    host.expect_only(Call::GetViewport(rect));
    assert_eq!(host.rects[rect], Rect::new(7, 8, 9, 10));
}

#[test]
fn test_viewport_entrypoints_projection_push_pop_order() {
    let mut host = fixture();
    host.device = Some(0);

    // Push and pop reach the device once each, in call order, around the
    // projection they bracket.
    let inner = [0.0f32, 4.0, 0.0, 3.0, -1.0, 1.0];
    viewport::projection_push(&mut host);
    viewport::ortho(
        &mut host, inner[0], inner[1], inner[2], inner[3], inner[4], inner[5],
    );
    viewport::projection_push(&mut host);
    viewport::frustum(
        &mut host, inner[0], inner[1], inner[2], inner[3], inner[4], inner[5],
    );
    viewport::projection_pop(&mut host);
    viewport::projection_pop(&mut host);
    let order = [
        Call::ProjectionPush,
        Call::Ortho(planes(
            inner[0], inner[1], inner[2], inner[3], inner[4], inner[5],
        )),
        Call::ProjectionPush,
        Call::Frustum(planes(
            inner[0], inner[1], inner[2], inner[3], inner[4], inner[5],
        )),
        Call::ProjectionPop,
        Call::ProjectionPop,
    ];
    let calls: Vec<_> = host
        .events
        .iter()
        .map(|&(device, call)| {
            assert_eq!(device, 0);
            call
        })
        .collect();
    assert_eq!(calls, order);
    assert!(host.logs.is_empty());
    host.events.clear();

    // Pop is forwarded even with nothing pushed: the device owns the stack.
    viewport::projection_pop(&mut host);
    host.expect_only(Call::ProjectionPop);
}
