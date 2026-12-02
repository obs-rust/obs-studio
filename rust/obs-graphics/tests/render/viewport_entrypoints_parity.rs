//! Tier 3: the Rust viewport, scissor and projection calls against the
//! original C (`viewport-entrypoints.c.h`, compiled as `oracle_gs_*` with its
//! own copy of `gs_valid` and `ptr_valid`) over the real private graphics
//! layout, a stand-in context, a recording device and a recording `blog`.
//! Both sides see the same context, device and reported viewport; the test
//! compares the device calls (with their device, arguments and rect
//! identity), the caller's rect after a getter and the log lines, call by
//! call. Inputs: the characterized viewport, scissor and projection matrix,
//! projection push/pop order, i32 extremes, NULL rects, signed zero, NaN and
//! infinities, random sequences, both devices and no context. No intentional
//! differences.
use obs_c_oracle as _;
use obs_graphics::ffi::viewport_entrypoints as rust;
use proptest::prelude::*;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
}

/// What a device call received for its rect: the getter's output or the
/// scissor pointer, normalized so two runs can compare identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RectRef {
    Null,
    Get,
    Scissor,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Event {
    call: c_int,
    device: *const c_void,
    args: [i32; 4],
    planes: [u32; 6],
    rect: *const c_void,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Call {
    call: c_int,
    device: usize,
    args: [i32; 4],
    planes: [u32; 6],
    rect: RectRef,
}

const NO_EVENT: Event = Event {
    call: -1,
    device: ptr::null(),
    args: [0; 4],
    planes: [0; 6],
    rect: ptr::null(),
};

unsafe extern "C" {
    fn oracle_gs_set_viewport(x: c_int, y: c_int, width: c_int, height: c_int);
    fn oracle_gs_get_viewport(rect: *mut Rect);
    fn oracle_gs_set_scissor_rect(rect: *const Rect);
    fn oracle_gs_ortho(left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32);
    fn oracle_gs_frustum(left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32);
    fn oracle_gs_projection_push();
    fn oracle_gs_projection_pop();
    fn oracle_viewport_entry_reset(context: bool, device: *mut c_void);
    fn oracle_viewport_entry_device_set(x: c_int, y: c_int, cx: c_int, cy: c_int);
    fn oracle_viewport_entry_events(out: *mut Event, max: usize) -> usize;
    fn oracle_viewport_entry_logs() -> u32;
    fn oracle_viewport_entry_level() -> c_int;
    fn oracle_viewport_entry_log() -> *const c_char;
}

static DEVICES: [u8; 2] = [0; 2];
const INITIAL: Rect = Rect {
    x: 3,
    y: 5,
    cx: 640,
    cy: 360,
};

fn device(index: usize) -> *mut c_void {
    ptr::from_ref(&DEVICES[index]).cast_mut().cast()
}

#[derive(Clone, Copy, Debug)]
enum Command {
    SetViewport(i32, i32, i32, i32),
    GetViewport { null: bool },
    SetScissorRect { null: bool },
    Ortho([u32; 6]),
    Frustum([u32; 6]),
    ProjectionPush,
    ProjectionPop,
}

impl Command {
    fn name(self) -> &'static str {
        match self {
            Self::SetViewport(..) => "gs_set_viewport",
            Self::GetViewport { .. } => "gs_get_viewport",
            Self::SetScissorRect { .. } => "gs_set_scissor_rect",
            Self::Ortho(_) => "gs_ortho",
            Self::Frustum(_) => "gs_frustum",
            Self::ProjectionPush => "gs_projection_push",
            Self::ProjectionPop => "gs_projection_pop",
        }
    }
}

#[derive(Debug, PartialEq)]
struct Observed {
    calls: Vec<Call>,
    logs: u32,
    level: c_int,
    log: Vec<u8>,
    /// The caller's rect after the step.
    rect: Rect,
}

/// Invoke one command on the original C or the Rust shim.
fn invoke(command: Command, original: bool, rect: *mut Rect, scissor: *const Rect) {
    // SAFETY: the stand-in context is current on this thread (the caller
    // reset it); `rect` and `scissor` are the caller's own storage, and the
    // recording device only writes through `rect` for a getter.
    unsafe {
        match (command, original) {
            (Command::SetViewport(x, y, w, h), true) => oracle_gs_set_viewport(x, y, w, h),
            (Command::SetViewport(x, y, w, h), false) => rust::gs_set_viewport(x, y, w, h),
            (Command::GetViewport { null: true }, true) => oracle_gs_get_viewport(ptr::null_mut()),
            (Command::GetViewport { null: true }, false) => rust::gs_get_viewport(ptr::null_mut()),
            (Command::GetViewport { null: false }, true) => oracle_gs_get_viewport(rect),
            (Command::GetViewport { null: false }, false) => rust::gs_get_viewport(rect.cast()),
            (Command::SetScissorRect { null: true }, true) => {
                oracle_gs_set_scissor_rect(ptr::null())
            }
            (Command::SetScissorRect { null: true }, false) => {
                rust::gs_set_scissor_rect(ptr::null())
            }
            (Command::SetScissorRect { null: false }, true) => oracle_gs_set_scissor_rect(scissor),
            (Command::SetScissorRect { null: false }, false) => {
                rust::gs_set_scissor_rect(scissor.cast())
            }
            (Command::Ortho(p), true) => oracle_gs_ortho(
                f32::from_bits(p[0]),
                f32::from_bits(p[1]),
                f32::from_bits(p[2]),
                f32::from_bits(p[3]),
                f32::from_bits(p[4]),
                f32::from_bits(p[5]),
            ),
            (Command::Ortho(p), false) => rust::gs_ortho(
                f32::from_bits(p[0]),
                f32::from_bits(p[1]),
                f32::from_bits(p[2]),
                f32::from_bits(p[3]),
                f32::from_bits(p[4]),
                f32::from_bits(p[5]),
            ),
            (Command::Frustum(p), true) => oracle_gs_frustum(
                f32::from_bits(p[0]),
                f32::from_bits(p[1]),
                f32::from_bits(p[2]),
                f32::from_bits(p[3]),
                f32::from_bits(p[4]),
                f32::from_bits(p[5]),
            ),
            (Command::Frustum(p), false) => rust::gs_frustum(
                f32::from_bits(p[0]),
                f32::from_bits(p[1]),
                f32::from_bits(p[2]),
                f32::from_bits(p[3]),
                f32::from_bits(p[4]),
                f32::from_bits(p[5]),
            ),
            (Command::ProjectionPush, true) => oracle_gs_projection_push(),
            (Command::ProjectionPush, false) => rust::gs_projection_push(),
            (Command::ProjectionPop, true) => oracle_gs_projection_pop(),
            (Command::ProjectionPop, false) => rust::gs_projection_pop(),
        }
    }
}

/// Run `commands` on one implementation, snapshotting after each one.
fn run(original: bool, context: bool, device_index: usize, commands: &[Command]) -> Vec<Observed> {
    let mut rect = Rect {
        x: -1,
        y: -2,
        cx: -3,
        cy: -4,
    };
    let scissor = Rect {
        x: 11,
        y: -12,
        cx: 13,
        cy: 14,
    };
    let rect_ptr = ptr::from_mut(&mut rect);
    let scissor_ptr = ptr::from_ref(&scissor);
    // SAFETY: the stand-in context is this thread's and is reset before the
    // run; every pointer passed is the caller's own rect or NULL, and the
    // device only records or writes through them.
    unsafe {
        oracle_viewport_entry_reset(context, device(device_index));
        oracle_viewport_entry_device_set(INITIAL.x, INITIAL.y, INITIAL.cx, INITIAL.cy);
        let mut seen = Vec::new();
        for &command in commands {
            invoke(command, original, rect_ptr, scissor_ptr);
            let mut events = [NO_EVENT; 64];
            let n = oracle_viewport_entry_events(events.as_mut_ptr(), events.len());
            let calls = events[..n]
                .iter()
                .map(|event| Call {
                    call: event.call,
                    device: event.device as usize,
                    args: event.args,
                    planes: event.planes,
                    rect: if event.rect.is_null() {
                        RectRef::Null
                    } else if event.rect == (rect_ptr as *const c_void) {
                        RectRef::Get
                    } else {
                        assert_eq!(event.rect, scissor_ptr as *const c_void);
                        RectRef::Scissor
                    },
                })
                .collect();
            seen.push(Observed {
                calls,
                logs: oracle_viewport_entry_logs(),
                level: oracle_viewport_entry_level(),
                log: CStr::from_ptr(oracle_viewport_entry_log())
                    .to_bytes()
                    .to_vec(),
                rect,
            });
        }
        seen
    }
}

fn compare(context: bool, device_index: usize, commands: &[Command]) {
    let original = run(true, context, device_index, commands);
    let ported = run(false, context, device_index, commands);
    assert_eq!(
        ported, original,
        "context={context} device={device_index} commands={commands:?}"
    );
}

/// The C behavior itself, so a fault common to both sides shows too.
fn check(command: Command, context: bool, device_index: usize, step: &Observed) {
    let device = device(device_index).cast_const() as usize;
    if !context {
        assert!(step.calls.is_empty());
        assert_eq!((step.logs, step.level), (1, 400));
        let line = format!("{}: called while not in a graphics context", command.name());
        assert_eq!(step.log, line.as_bytes());
        return;
    }
    match command {
        Command::GetViewport { null: true } => {
            assert!(step.calls.is_empty());
            assert_eq!((step.logs, step.level), (1, 400));
            assert_eq!(step.log, b"gs_get_viewport: Null 'rect' parameter");
        }
        _ => {
            assert_eq!(step.logs, 0);
            assert_eq!(step.calls.len(), 1);
            assert_eq!(step.calls[0].device, device);
        }
    }
}

fn planes(values: [f32; 6]) -> [u32; 6] {
    values.map(f32::to_bits)
}

fn edge_commands() -> Vec<Command> {
    let mut commands = vec![Command::GetViewport { null: false }];
    for (x, y, cx, cy) in [
        (0, 0, 1920, 1080),
        (-16, 32, 0, 0),
        (i32::MIN, i32::MAX, -1, i32::MIN),
    ] {
        commands.push(Command::SetViewport(x, y, cx, cy));
        // The getter asks the device each time, into the caller's own rect.
        commands.push(Command::GetViewport { null: false });
    }
    // A NULL rect inside a context is ptr_valid's line, and no dispatch.
    commands.push(Command::GetViewport { null: true });
    // The scissor rect is handed over as the caller's pointer, NULL included.
    commands.push(Command::SetScissorRect { null: false });
    commands.push(Command::SetScissorRect { null: true });
    let sets = [
        [0.0, 1920.0, 0.0, 1080.0, -100.0, 100.0],
        [-1.5, 2.25, 3.0, -4.75, 0.125, 1000.0],
        [-0.0, f32::INFINITY, f32::NEG_INFINITY, 1e-30, 3.4e38, -2.0],
    ];
    for set in sets {
        commands.push(Command::Ortho(planes(set)));
        commands.push(Command::Frustum(planes(set)));
    }
    // Bit for bit: a NaN payload passes through unchanged.
    commands.push(Command::Ortho(planes([
        f32::NAN,
        1.0,
        f32::NAN,
        2.0,
        f32::NAN,
        3.0,
    ])));
    commands
}

fn projection_order() -> Vec<Command> {
    let inner = planes([0.0, 4.0, 0.0, 3.0, -1.0, 1.0]);
    vec![
        Command::ProjectionPush,
        Command::Ortho(inner),
        Command::ProjectionPush,
        Command::Frustum(inner),
        Command::ProjectionPop,
        Command::ProjectionPop,
        // Pop is forwarded even with nothing pushed: the device owns the stack.
        Command::ProjectionPop,
    ]
}

#[test]
fn characterized_edges_match_c() {
    for commands in [edge_commands(), projection_order()] {
        for context in [false, true] {
            for device_index in 0..2 {
                compare(context, device_index, &commands);
            }
        }
    }
    for command in edge_commands() {
        for context in [false, true] {
            for device_index in 0..2 {
                let observed = run(false, context, device_index, &[command]);
                check(command, context, device_index, &observed[0]);
            }
        }
    }
}

fn command() -> impl Strategy<Value = Command> {
    let planes = || proptest::array::uniform6(any::<u32>());
    prop_oneof![
        (any::<i32>(), any::<i32>(), any::<i32>(), any::<i32>())
            .prop_map(|(x, y, w, h)| Command::SetViewport(x, y, w, h)),
        any::<bool>().prop_map(|null| Command::GetViewport { null }),
        any::<bool>().prop_map(|null| Command::SetScissorRect { null }),
        planes().prop_map(Command::Ortho),
        planes().prop_map(Command::Frustum),
        Just(Command::ProjectionPush),
        Just(Command::ProjectionPop),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None, ..ProptestConfig::default()
    })]
    #[test]
    fn random_sequences_match_c(
        steps in prop::collection::vec((any::<bool>(), 0usize..2, command()), 1..=16),
    ) {
        for (context, device_index, command) in steps {
            compare(context, device_index, &[command, command]);
        }
    }
}
