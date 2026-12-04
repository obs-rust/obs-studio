//! Tier 3: original C, production field adapters and Rust ABI over one real
//! thread-local recording backend. Results, one call per command (none for
//! `gs_get_effect`), pointer identity (NULL included) and exact logs match.
use obs_c_oracle as _;
use obs_graphics::ffi::device_dispatch as rust;
use proptest::prelude::*;
use std::ffi::{CStr, c_char, c_float, c_int, c_void};
use std::ptr;

type AdapterCallback = unsafe extern "C" fn(*mut c_void, *const c_char, u32) -> bool;

unsafe extern "C" {
    fn oracle_gs_enum_adapters(callback: Option<AdapterCallback>, param: *mut c_void);
    fn oracle_gs_framebuffer_srgb_enabled() -> bool;
    fn oracle_gs_is_monitor_hdr(monitor: *mut c_void) -> bool;
    fn oracle_gs_get_render_target() -> *mut c_void;
    fn oracle_gs_get_zstencil_target() -> *mut c_void;
    fn oracle_gs_set_render_target_with_color_space(
        texture: *mut c_void,
        zstencil: *mut c_void,
        space: c_int,
    );
    fn oracle_gs_enable_framebuffer_srgb(enable: bool);
    fn oracle_gs_stage_texture(dst: *mut c_void, src: *mut c_void);
    fn oracle_gs_get_color_space() -> c_int;
    fn oracle_gs_debug_marker_begin(color: *const c_float, markername: *const c_char);
    fn oracle_gs_debug_marker_end();
    fn oracle_gs_get_effect() -> *mut c_void;

    fn oracle_device_dispatch_reset(
        context: bool,
        enum_export: bool,
        enum_result: bool,
        srgb_result: bool,
        hdr_result: bool,
        device: *mut c_void,
        render_target: *mut c_void,
        zstencil: *mut c_void,
        color_space: c_int,
        effect: *mut c_void,
    );
    fn oracle_device_dispatch_finish();
    fn oracle_device_dispatch_callback() -> AdapterCallback;
    fn oracle_device_dispatch_calls() -> u32;
    fn oracle_device_dispatch_kind(i: u32) -> c_int;
    fn oracle_device_dispatch_device(i: u32) -> *const c_void;
    fn oracle_device_dispatch_a(i: u32) -> *const c_void;
    fn oracle_device_dispatch_b(i: u32) -> *const c_void;
    fn oracle_device_dispatch_space(i: u32) -> c_int;
    fn oracle_device_dispatch_flag(i: u32) -> bool;
    fn oracle_device_dispatch_markername(i: u32) -> *const c_char;
    fn oracle_device_dispatch_markername_text(i: u32) -> *const c_char;
    fn oracle_device_dispatch_color(i: u32) -> *const c_void;
    fn oracle_device_dispatch_callback_present(i: u32) -> bool;
    fn oracle_device_dispatch_callback_is_ours(i: u32) -> bool;
    fn oracle_device_dispatch_param(i: u32) -> *mut c_void;
    fn oracle_device_dispatch_adapter_calls() -> u32;
    fn oracle_device_dispatch_adapter_param() -> *mut c_void;
    fn oracle_device_dispatch_adapter_name() -> *const c_char;
    fn oracle_device_dispatch_adapter_id() -> u32;
    fn oracle_device_dispatch_logs() -> u32;
    fn oracle_device_dispatch_level() -> c_int;
    fn oracle_device_dispatch_log() -> *const c_char;
    fn oracle_device_dispatch_swap_marker_event(i: u32);
}

static DEVICES: [u8; 2] = [0; 2];
static TEXTURES: [u8; 2] = [0; 2];
static ZSTENCILS: [u8; 2] = [0; 2];
static STAGES: [u8; 2] = [0; 2];
static MONITORS: [u8; 2] = [0; 2];
static EFFECTS: [u8; 2] = [0; 2];
static PARAMS: [u8; 2] = [0; 2];
static COLORS: [u8; 2] = [0; 2];
static MARKERS: [&CStr; 3] = [c"marker", c"other", c""];

const DD_ENUM: i32 = 0;
const DD_FRAMEBUFFER_SRGB_ENABLED: i32 = 1;
const DD_IS_MONITOR_HDR: i32 = 2;
const DD_GET_RENDER_TARGET: i32 = 3;
const DD_GET_ZSTENCIL_TARGET: i32 = 4;
const DD_SET_RENDER_TARGET_WITH_COLOR_SPACE: i32 = 5;
const DD_ENABLE_FRAMEBUFFER_SRGB: i32 = 6;
const DD_STAGE_TEXTURE: i32 = 7;
const DD_GET_COLOR_SPACE: i32 = 8;
const DD_DEBUG_MARKER_BEGIN: i32 = 9;
const DD_DEBUG_MARKER_END: i32 = 10;

#[derive(Clone, Copy, Debug)]
enum Op {
    EnumAdapters {
        callback: Option<usize>,
        param: usize,
    },
    FramebufferSrgbEnabled,
    IsMonitorHdr {
        monitor: Option<usize>,
    },
    GetRenderTarget,
    GetZstencilTarget,
    SetRenderTargetWithColorSpace {
        texture: Option<usize>,
        zstencil: Option<usize>,
        space: i32,
    },
    EnableFramebufferSrgb(bool),
    StageTexture {
        dst: Option<usize>,
        src: Option<usize>,
    },
    GetColorSpace,
    DebugMarkerBegin {
        name: Option<usize>,
        color: Option<usize>,
    },
    DebugMarkerEnd,
    GetEffect,
}

#[derive(Clone, Copy, Debug)]
struct Step {
    context: bool,
    enum_export: bool,
    enum_result: bool,
    srgb_result: bool,
    hdr_result: bool,
    device: usize,
    render_target: Option<usize>,
    zstencil_target: Option<usize>,
    color_space: i32,
    effect: Option<usize>,
    op: Op,
}

#[derive(Debug, PartialEq)]
enum Value {
    None,
    Bool(bool),
    Int(i32),
    Ptr(*const c_void),
}

#[derive(Debug, PartialEq)]
struct Observed {
    value: Value,
    calls: u32,
    kind: i32,
    device: *const c_void,
    a: *const c_void,
    b: *const c_void,
    space: i32,
    flag: bool,
    markername_text: Vec<u8>,
    markername: Option<*const c_void>,
    color: *const c_void,
    callback_present: bool,
    callback_is_ours: bool,
    param: *const c_void,
    adapter_calls: u32,
    adapter_param: *const c_void,
    adapter_name: Vec<u8>,
    adapter_id: u32,
    logs: u32,
    level: i32,
    message: Vec<u8>,
}

fn token(values: &'static [u8; 2], index: usize) -> *mut c_void {
    ptr::from_ref(&values[index]).cast_mut().cast()
}

fn option_token(values: &'static [u8; 2], index: Option<usize>) -> *mut c_void {
    index.map_or(ptr::null_mut(), |index| token(values, index))
}

fn name(index: Option<usize>) -> *const c_char {
    index.map_or(ptr::null(), |index| MARKERS[index].as_ptr())
}

fn entry_name(op: Op) -> &'static str {
    match op {
        Op::EnumAdapters { .. } => "gs_enum_adapters",
        Op::FramebufferSrgbEnabled => "gs_framebuffer_srgb_enabled",
        Op::IsMonitorHdr { .. } => "gs_is_monitor_hdr",
        Op::GetRenderTarget => "gs_get_render_target",
        Op::GetZstencilTarget => "gs_get_zstencil_target",
        Op::SetRenderTargetWithColorSpace { .. } => "gs_set_render_target_with_color_space",
        Op::EnableFramebufferSrgb(_) => "gs_enable_framebuffer_srgb",
        Op::StageTexture { .. } => "gs_stage_texture",
        Op::GetColorSpace => "gs_get_color_space",
        Op::DebugMarkerBegin { .. } => "gs_debug_marker_begin",
        Op::DebugMarkerEnd => "gs_debug_marker_end",
        Op::GetEffect => "gs_get_effect",
    }
}

fn op_kind(op: Op) -> i32 {
    match op {
        Op::EnumAdapters { .. } => DD_ENUM,
        Op::FramebufferSrgbEnabled => DD_FRAMEBUFFER_SRGB_ENABLED,
        Op::IsMonitorHdr { .. } => DD_IS_MONITOR_HDR,
        Op::GetRenderTarget => DD_GET_RENDER_TARGET,
        Op::GetZstencilTarget => DD_GET_ZSTENCIL_TARGET,
        Op::SetRenderTargetWithColorSpace { .. } => DD_SET_RENDER_TARGET_WITH_COLOR_SPACE,
        Op::EnableFramebufferSrgb(_) => DD_ENABLE_FRAMEBUFFER_SRGB,
        Op::StageTexture { .. } => DD_STAGE_TEXTURE,
        Op::GetColorSpace => DD_GET_COLOR_SPACE,
        Op::DebugMarkerBegin { .. } => DD_DEBUG_MARKER_BEGIN,
        Op::DebugMarkerEnd => DD_DEBUG_MARKER_END,
        Op::GetEffect => DD_GET_RENDER_TARGET + 100,
    }
}

fn default_value(op: Op) -> Value {
    match op {
        Op::EnumAdapters { .. }
        | Op::SetRenderTargetWithColorSpace { .. }
        | Op::EnableFramebufferSrgb(_)
        | Op::StageTexture { .. }
        | Op::DebugMarkerBegin { .. }
        | Op::DebugMarkerEnd => Value::None,
        Op::FramebufferSrgbEnabled | Op::IsMonitorHdr { .. } => Value::Bool(false),
        Op::GetColorSpace => Value::Int(0),
        Op::GetRenderTarget | Op::GetZstencilTarget | Op::GetEffect => Value::Ptr(ptr::null()),
    }
}

#[expect(clippy::too_many_lines, reason = "one arm per characterized export")]
fn call(ported: bool, step: Step) -> Value {
    let device = token(&DEVICES, step.device);
    let render_target = option_token(&TEXTURES, step.render_target);
    let zstencil_target = option_token(&ZSTENCILS, step.zstencil_target);
    let effect = option_token(&EFFECTS, step.effect);

    // SAFETY: the fixture and the context are thread-local; every pointer is
    // a static token only compared by identity.
    unsafe {
        oracle_device_dispatch_reset(
            step.context,
            step.enum_export,
            step.enum_result,
            step.srgb_result,
            step.hdr_result,
            device,
            render_target,
            zstencil_target,
            step.color_space,
            effect,
        );
        match step.op {
            Op::EnumAdapters { callback, param } => {
                let callback = callback.map(|_| oracle_device_dispatch_callback());
                let param = token(&PARAMS, param);
                if ported {
                    rust::gs_enum_adapters(callback, param);
                } else {
                    oracle_gs_enum_adapters(callback, param);
                }
                Value::None
            }
            Op::FramebufferSrgbEnabled => Value::Bool(if ported {
                rust::gs_framebuffer_srgb_enabled()
            } else {
                oracle_gs_framebuffer_srgb_enabled()
            }),
            Op::IsMonitorHdr { monitor } => {
                let monitor = option_token(&MONITORS, monitor);
                Value::Bool(if ported {
                    rust::gs_is_monitor_hdr(monitor)
                } else {
                    oracle_gs_is_monitor_hdr(monitor)
                })
            }
            Op::GetRenderTarget => Value::Ptr(if ported {
                rust::gs_get_render_target()
            } else {
                oracle_gs_get_render_target()
            }),
            Op::GetZstencilTarget => Value::Ptr(if ported {
                rust::gs_get_zstencil_target()
            } else {
                oracle_gs_get_zstencil_target()
            }),
            Op::SetRenderTargetWithColorSpace {
                texture,
                zstencil,
                space,
            } => {
                let texture = option_token(&TEXTURES, texture);
                let zstencil = option_token(&ZSTENCILS, zstencil);
                if ported {
                    rust::gs_set_render_target_with_color_space(texture, zstencil, space);
                } else {
                    oracle_gs_set_render_target_with_color_space(texture, zstencil, space);
                }
                Value::None
            }
            Op::EnableFramebufferSrgb(enable) => {
                if ported {
                    rust::gs_enable_framebuffer_srgb(enable);
                } else {
                    oracle_gs_enable_framebuffer_srgb(enable);
                }
                Value::None
            }
            Op::StageTexture { dst, src } => {
                let dst = option_token(&STAGES, dst);
                let src = option_token(&TEXTURES, src);
                if ported {
                    rust::gs_stage_texture(dst, src);
                } else {
                    oracle_gs_stage_texture(dst, src);
                }
                Value::None
            }
            Op::GetColorSpace => Value::Int(if ported {
                rust::gs_get_color_space()
            } else {
                oracle_gs_get_color_space()
            }),
            Op::DebugMarkerBegin {
                name: marker,
                color,
            } => {
                let color = option_token(&COLORS, color).cast::<c_float>();
                let marker = name(marker);
                if ported {
                    rust::gs_debug_marker_begin(color, marker);
                } else {
                    oracle_gs_debug_marker_begin(color, marker);
                }
                Value::None
            }
            Op::DebugMarkerEnd => {
                if ported {
                    rust::gs_debug_marker_end();
                } else {
                    oracle_gs_debug_marker_end();
                }
                Value::None
            }
            Op::GetEffect => Value::Ptr(if ported {
                rust::gs_get_effect()
            } else {
                oracle_gs_get_effect()
            }),
        }
    }
}

fn run(ported: bool, step: Step, swap_marker: bool) -> Observed {
    let value = call(ported, step);
    // SAFETY: reads this thread's recording after the call.
    unsafe {
        if swap_marker {
            oracle_device_dispatch_swap_marker_event(0);
        }
        let calls = oracle_device_dispatch_calls();
        let markername = match step.op {
            Op::DebugMarkerBegin { name: Some(_), .. } => {
                Some(oracle_device_dispatch_markername(0).cast())
            }
            _ => None,
        };
        let observed = Observed {
            value,
            calls,
            kind: oracle_device_dispatch_kind(0),
            device: oracle_device_dispatch_device(0),
            a: oracle_device_dispatch_a(0),
            b: oracle_device_dispatch_b(0),
            space: oracle_device_dispatch_space(0),
            flag: oracle_device_dispatch_flag(0),
            markername_text: CStr::from_ptr(oracle_device_dispatch_markername_text(0))
                .to_bytes()
                .to_vec(),
            markername,
            color: oracle_device_dispatch_color(0),
            callback_present: oracle_device_dispatch_callback_present(0),
            callback_is_ours: oracle_device_dispatch_callback_is_ours(0),
            param: oracle_device_dispatch_param(0),
            adapter_calls: oracle_device_dispatch_adapter_calls(),
            adapter_param: oracle_device_dispatch_adapter_param(),
            adapter_name: CStr::from_ptr(oracle_device_dispatch_adapter_name())
                .to_bytes()
                .to_vec(),
            adapter_id: oracle_device_dispatch_adapter_id(),
            logs: oracle_device_dispatch_logs(),
            level: oracle_device_dispatch_level(),
            message: CStr::from_ptr(oracle_device_dispatch_log())
                .to_bytes()
                .to_vec(),
        };
        oracle_device_dispatch_finish();
        observed
    }
}

#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "one branch per characterized export"
)]
fn check_context(step: Step, ported: &Observed) {
    let name = entry_name(step.op);
    if !step.context {
        assert_eq!(ported.value, default_value(step.op), "{step:?}");
        assert_eq!(
            (
                ported.calls,
                ported.logs,
                ported.level,
                ported.adapter_calls
            ),
            (0, 1, 400, 0),
            "{step:?}"
        );
        assert_eq!(
            ported.message,
            format!("{name}: called while not in a graphics context").as_bytes(),
            "{step:?}"
        );
        return;
    }

    match step.op {
        Op::EnumAdapters { callback: None, .. } => {
            assert_eq!(ported.value, Value::None);
            assert_eq!((ported.calls, ported.logs, ported.adapter_calls), (0, 1, 0));
            assert_eq!(ported.level, 400);
            assert_eq!(
                ported.message,
                format!("{name}: Null 'callback_obj.obj' parameter").as_bytes()
            );
            return;
        }
        Op::EnumAdapters {
            callback: Some(_),
            param,
        } => {
            assert_eq!(ported.logs, 0, "{step:?}");
            let param = token(&PARAMS, param).cast_const();
            match (step.enum_export, step.enum_result) {
                (false, _) => assert_eq!((ported.calls, ported.adapter_calls), (0, 1), "{step:?}"),
                (true, true) => {
                    assert_eq!((ported.calls, ported.adapter_calls), (1, 0), "{step:?}")
                }
                (true, false) => {
                    assert_eq!((ported.calls, ported.adapter_calls), (1, 1), "{step:?}")
                }
            }
            if ported.calls == 1 {
                assert_eq!(ported.kind, DD_ENUM);
                assert!(ported.callback_present && ported.callback_is_ours);
                assert_eq!(ported.param, param);
            }
            if ported.adapter_calls == 1 {
                assert_eq!(ported.adapter_param, param);
                assert_eq!(ported.adapter_name, b"Default");
                assert_eq!(ported.adapter_id, 0);
            } else {
                assert_eq!(ported.adapter_name, b"");
            }
            return;
        }
        _ => {}
    }

    assert_eq!(ported.logs, 0, "{step:?}");
    let expected_calls = u32::from(!matches!(step.op, Op::GetEffect));
    assert_eq!(ported.calls, expected_calls, "{step:?}");
    if ported.calls == 1 {
        assert_eq!(ported.kind, op_kind(step.op), "{step:?}");
        assert_eq!(ported.device, token(&DEVICES, step.device).cast_const());
    }
    match step.op {
        Op::FramebufferSrgbEnabled => {
            assert_eq!(ported.value, Value::Bool(step.srgb_result));
        }
        Op::IsMonitorHdr { monitor } => {
            assert_eq!(ported.value, Value::Bool(step.hdr_result));
            assert_eq!(
                ported.a,
                option_token(&MONITORS, monitor).cast_const(),
                "{step:?}"
            );
        }
        Op::GetRenderTarget => {
            assert_eq!(
                ported.value,
                Value::Ptr(option_token(&TEXTURES, step.render_target).cast_const())
            );
        }
        Op::GetZstencilTarget => {
            assert_eq!(
                ported.value,
                Value::Ptr(option_token(&ZSTENCILS, step.zstencil_target).cast_const())
            );
        }
        Op::SetRenderTargetWithColorSpace {
            texture,
            zstencil,
            space,
        } => {
            assert_eq!(ported.a, option_token(&TEXTURES, texture).cast_const());
            assert_eq!(ported.b, option_token(&ZSTENCILS, zstencil).cast_const());
            assert_eq!(ported.space, space);
        }
        Op::EnableFramebufferSrgb(enable) => assert_eq!(ported.flag, enable),
        Op::StageTexture { dst, src } => {
            assert_eq!(ported.a, option_token(&STAGES, dst).cast_const());
            assert_eq!(ported.b, option_token(&TEXTURES, src).cast_const());
        }
        Op::GetColorSpace => assert_eq!(ported.value, Value::Int(step.color_space)),
        Op::DebugMarkerBegin {
            name: marker,
            color,
        } => {
            let expected = marker.map_or("(null)", |index| MARKERS[index].to_str().unwrap());
            assert_eq!(ported.markername_text, expected.as_bytes(), "{step:?}");
            assert_eq!(
                ported.color,
                option_token(&COLORS, color).cast_const(),
                "{step:?}"
            );
            if let Some(index) = marker {
                assert_eq!(
                    ported.markername,
                    Some(MARKERS[index].as_ptr().cast()),
                    "{step:?}"
                );
            }
        }
        Op::DebugMarkerEnd => {}
        Op::GetEffect => {
            assert_eq!(
                ported.value,
                Value::Ptr(option_token(&EFFECTS, step.effect).cast_const())
            );
        }
        Op::EnumAdapters { .. } => unreachable!(),
    }
}

fn compare(step: Step) {
    let original = run(false, step, false);
    let ported = run(true, step, false);
    assert_eq!(ported, original, "{step:?}");
    check_context(step, &ported);

    // A port that passed the marker's color where the name belongs must fail
    // both this matrix and the random sequences below.
    if step.context
        && let Op::DebugMarkerBegin { name, color } = step.op
        && (name.is_some() || color.is_some())
    {
        let swapped = run(true, step, true);
        assert_ne!(
            swapped, original,
            "swapped marker arguments survived: {step:?}"
        );
    }
}

fn base(op: Op) -> Step {
    Step {
        context: true,
        enum_export: true,
        enum_result: true,
        srgb_result: false,
        hdr_result: false,
        device: 0,
        render_target: None,
        zstencil_target: None,
        color_space: 0,
        effect: None,
        op,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "the characterized matrix lists every export's dimensions"
)]
fn matrix() -> Vec<Step> {
    let mut steps = Vec::new();
    let spaces = [0, 1, 2, 3, -1, 99];
    for device in [0, 1] {
        let b = Step {
            device,
            ..base(Op::FramebufferSrgbEnabled)
        };
        for context in [false, true] {
            for enum_export in [false, true] {
                for enum_result in [false, true] {
                    for callback in [None, Some(0)] {
                        for param in [0, 1] {
                            steps.push(Step {
                                context,
                                enum_export,
                                enum_result,
                                op: Op::EnumAdapters { callback, param },
                                ..b
                            });
                        }
                    }
                }
            }
            for srgb_result in [false, true] {
                steps.push(Step {
                    context,
                    srgb_result,
                    op: Op::FramebufferSrgbEnabled,
                    ..b
                });
            }
            for hdr_result in [false, true] {
                for monitor in [None, Some(0), Some(1)] {
                    steps.push(Step {
                        context,
                        hdr_result,
                        op: Op::IsMonitorHdr { monitor },
                        ..b
                    });
                }
            }
            for render_target in [None, Some(0), Some(1)] {
                steps.push(Step {
                    context,
                    render_target,
                    op: Op::GetRenderTarget,
                    ..b
                });
            }
            for zstencil_target in [None, Some(0)] {
                steps.push(Step {
                    context,
                    zstencil_target,
                    op: Op::GetZstencilTarget,
                    ..b
                });
            }
            for texture in [None, Some(0), Some(1)] {
                for zstencil in [None, Some(0)] {
                    for space in spaces {
                        steps.push(Step {
                            context,
                            op: Op::SetRenderTargetWithColorSpace {
                                texture,
                                zstencil,
                                space,
                            },
                            ..b
                        });
                    }
                }
            }
            for enable in [false, true] {
                steps.push(Step {
                    context,
                    op: Op::EnableFramebufferSrgb(enable),
                    ..b
                });
            }
            for dst in [None, Some(0)] {
                for src in [None, Some(0), Some(1)] {
                    steps.push(Step {
                        context,
                        op: Op::StageTexture { dst, src },
                        ..b
                    });
                }
            }
            for color_space in spaces {
                steps.push(Step {
                    context,
                    color_space,
                    op: Op::GetColorSpace,
                    ..b
                });
            }
            for name in [None, Some(0), Some(1), Some(2)] {
                for color in [None, Some(0)] {
                    steps.push(Step {
                        context,
                        op: Op::DebugMarkerBegin { name, color },
                        ..b
                    });
                }
            }
            steps.push(Step {
                context,
                op: Op::DebugMarkerEnd,
                ..b
            });
            for effect in [None, Some(0)] {
                steps.push(Step {
                    context,
                    effect,
                    op: Op::GetEffect,
                    ..b
                });
            }
        }
    }
    steps
}

#[test]
fn characterized_matrix_matches_c() {
    for step in matrix() {
        compare(step);
    }
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (prop::option::of(0usize..2), 0usize..2)
            .prop_map(|(callback, param)| Op::EnumAdapters { callback, param }),
        Just(Op::FramebufferSrgbEnabled),
        prop::option::of(0usize..2).prop_map(|monitor| Op::IsMonitorHdr { monitor }),
        Just(Op::GetRenderTarget),
        Just(Op::GetZstencilTarget),
        (
            prop::option::of(0usize..2),
            prop::option::of(0usize..2),
            prop::sample::select(vec![0, 1, 2, 3, -1, 99]),
        )
            .prop_map(
                |(texture, zstencil, space)| Op::SetRenderTargetWithColorSpace {
                    texture,
                    zstencil,
                    space,
                }
            ),
        any::<bool>().prop_map(Op::EnableFramebufferSrgb),
        (prop::option::of(0usize..2), prop::option::of(0usize..2))
            .prop_map(|(dst, src)| Op::StageTexture { dst, src }),
        Just(Op::GetColorSpace),
        (prop::option::of(0usize..3), prop::option::of(0usize..2))
            .prop_map(|(name, color)| Op::DebugMarkerBegin { name, color }),
        Just(Op::DebugMarkerEnd),
        Just(Op::GetEffect),
    ]
}

fn strategy() -> impl Strategy<Value = Step> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        0usize..2,
        prop::option::of(0usize..2),
        prop::option::of(0usize..2),
        prop::sample::select(vec![0, 1, 2, 3, -1, 99]),
        prop::option::of(0usize..2),
        op_strategy(),
    )
        .prop_map(
            |(
                context,
                enum_export,
                enum_result,
                srgb_result,
                hdr_result,
                device,
                render_target,
                zstencil_target,
                color_space,
                effect,
                op,
            )| Step {
                context,
                enum_export,
                enum_result,
                srgb_result,
                hdr_result,
                device,
                render_target,
                zstencil_target,
                color_space,
                effect,
                op,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128), failure_persistence: None, ..ProptestConfig::default()
    })]
    #[test]
    fn random_sequences_match_c(steps in prop::collection::vec(strategy(), 1..=16)) {
        for step in steps {
            compare(step);
        }
    }
}
