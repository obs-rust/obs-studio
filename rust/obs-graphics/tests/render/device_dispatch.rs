//! Tier 1 mirrors every assertion of test_graphics_device_dispatch.c.
use obs_graphics::device_dispatch::{self as dispatch, Entry, GS_CS_SRGB, Host, Problem};
use std::ffi::{CStr, CString};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    EnumAdapters {
        callback: usize,
        param: usize,
    },
    FramebufferSrgbEnabled,
    IsMonitorHdr(Option<usize>),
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
        markername: String,
        color: Option<usize>,
    },
    DebugMarkerEnd,
}

#[derive(Default)]
struct Fixture {
    context: bool,
    enum_export: bool,
    enum_result: bool,
    srgb_enabled: bool,
    hdr: bool,
    render_target: Option<usize>,
    zstencil_target: Option<usize>,
    color_space: i32,
    effect: Option<usize>,
    calls: Vec<Call>,
    fallbacks: Vec<(usize, usize, String, u32)>,
    logs: Vec<(i32, String)>,
}

impl Host for Fixture {
    type Callback = usize;
    type Param = usize;
    type Texture = Option<usize>;
    type Zstencil = Option<usize>;
    type StageSurface = Option<usize>;
    type Monitor = Option<usize>;
    type Effect = Option<usize>;
    type Color = Option<usize>;

    fn has_context(&self) -> bool {
        self.context
    }

    fn debug(&mut self, entry: Entry, problem: Problem) {
        self.logs.push((400, problem.message(entry)));
    }

    fn has_enum_adapters(&self) -> bool {
        assert!(self.context, "context must precede callback field access");
        self.enum_export
    }

    fn enum_adapters(&mut self, callback: usize, param: usize) -> bool {
        assert!(self.context && self.enum_export);
        self.calls.push(Call::EnumAdapters { callback, param });
        self.enum_result
    }

    fn default_adapter(&mut self, callback: usize, param: usize) {
        assert!(self.context);
        self.fallbacks
            .push((callback, param, "Default".to_owned(), 0));
    }

    fn framebuffer_srgb_enabled(&mut self) -> bool {
        assert!(self.context);
        self.calls.push(Call::FramebufferSrgbEnabled);
        self.srgb_enabled
    }

    fn is_monitor_hdr(&mut self, monitor: Option<usize>) -> bool {
        assert!(self.context);
        self.calls.push(Call::IsMonitorHdr(monitor));
        self.hdr
    }

    fn render_target(&mut self) -> Option<usize> {
        assert!(self.context);
        self.calls.push(Call::GetRenderTarget);
        self.render_target
    }

    fn zstencil_target(&mut self) -> Option<usize> {
        assert!(self.context);
        self.calls.push(Call::GetZstencilTarget);
        self.zstencil_target
    }

    fn set_render_target_with_color_space(
        &mut self,
        texture: Option<usize>,
        zstencil: Option<usize>,
        space: i32,
    ) {
        assert!(self.context);
        self.calls.push(Call::SetRenderTargetWithColorSpace {
            texture,
            zstencil,
            space,
        });
    }

    fn enable_framebuffer_srgb(&mut self, enable: bool) {
        assert!(self.context);
        self.calls.push(Call::EnableFramebufferSrgb(enable));
    }

    fn stage_texture(&mut self, dst: Option<usize>, src: Option<usize>) {
        assert!(self.context);
        self.calls.push(Call::StageTexture { dst, src });
    }

    fn color_space(&mut self) -> i32 {
        assert!(self.context);
        self.calls.push(Call::GetColorSpace);
        self.color_space
    }

    fn debug_marker_begin(&mut self, markername: &CStr, color: Option<usize>) {
        assert!(self.context);
        self.calls.push(Call::DebugMarkerBegin {
            markername: markername.to_string_lossy().into_owned(),
            color,
        });
    }

    fn debug_marker_end(&mut self) {
        assert!(self.context);
        self.calls.push(Call::DebugMarkerEnd);
    }

    fn current_effect(&mut self) -> Option<usize> {
        assert!(self.context);
        self.effect
    }
}

fn context_fixture() -> Fixture {
    Fixture {
        context: true,
        ..Fixture::default()
    }
}

fn assert_context_log(host: &mut Fixture, entry: Entry) {
    assert_eq!(
        host.logs,
        [(400, Problem::NotInContext.message(entry))],
        "{entry:?}"
    );
    host.logs.clear();
}

fn expect_only(host: &mut Fixture, call: Call) {
    assert_eq!(host.calls, [call]);
    assert!(host.logs.is_empty());
    host.calls.clear();
}

#[test]
fn test_graphics_device_dispatch_no_context() {
    let mut host = Fixture::default();
    for phase in 0..2 {
        host.enum_export = phase == 0;
        host.calls.clear();
        host.fallbacks.clear();
        host.logs.clear();

        dispatch::enum_adapters(&mut host, Some(17), 23);
        assert_context_log(&mut host, Entry::EnumAdapters);
        assert!(host.fallbacks.is_empty());
        dispatch::framebuffer_srgb_enabled(&mut host);
        assert_context_log(&mut host, Entry::FramebufferSrgbEnabled);
        dispatch::is_monitor_hdr(&mut host, Some(3));
        assert_context_log(&mut host, Entry::IsMonitorHdr);
        assert_eq!(dispatch::get_render_target(&mut host), None);
        assert_context_log(&mut host, Entry::GetRenderTarget);
        assert_eq!(dispatch::get_zstencil_target(&mut host), None);
        assert_context_log(&mut host, Entry::GetZstencilTarget);
        dispatch::set_render_target_with_color_space(&mut host, Some(1), Some(2), 3);
        assert_context_log(&mut host, Entry::SetRenderTargetWithColorSpace);
        dispatch::enable_framebuffer_srgb(&mut host, true);
        assert_context_log(&mut host, Entry::EnableFramebufferSrgb);
        dispatch::stage_texture(&mut host, Some(4), Some(5));
        assert_context_log(&mut host, Entry::StageTexture);
        assert_eq!(dispatch::get_color_space(&mut host), None);
        assert_context_log(&mut host, Entry::GetColorSpace);
        dispatch::debug_marker_begin(&mut host, Some(c"marker"), Some(9));
        assert_context_log(&mut host, Entry::DebugMarkerBegin);
        dispatch::debug_marker_end(&mut host);
        assert_context_log(&mut host, Entry::DebugMarkerEnd);
        assert_eq!(dispatch::get_effect(&mut host), None);
        assert_context_log(&mut host, Entry::GetEffect);

        assert!(host.calls.is_empty());
        assert!(host.fallbacks.is_empty());
    }
}

#[test]
fn test_graphics_device_dispatch_enum_adapter_paths() {
    let mut host = context_fixture();
    host.enum_export = true;

    /* A NULL callback is the original's ptr_valid line and no dispatch. */
    dispatch::enum_adapters(&mut host, None, 23);
    assert_eq!(
        host.logs,
        [(
            400,
            Problem::NullAdapterCallback.message(Entry::EnumAdapters)
        )]
    );
    assert!(host.calls.is_empty());
    assert!(host.fallbacks.is_empty());
    host.logs.clear();

    /* An absent export falls straight back to one Default adapter. */
    host.enum_export = false;
    dispatch::enum_adapters(&mut host, Some(7), 23);
    assert!(host.calls.is_empty());
    assert!(host.logs.is_empty());
    assert_eq!(host.fallbacks, [(7, 23, "Default".to_owned(), 0)]);
    host.fallbacks.clear();

    /* A successful enumeration makes one device call and no fallback. */
    host.enum_export = true;
    host.enum_result = true;
    dispatch::enum_adapters(&mut host, Some(7), 23);
    expect_only(
        &mut host,
        Call::EnumAdapters {
            callback: 7,
            param: 23,
        },
    );
    assert!(host.fallbacks.is_empty());

    /* A declined enumeration makes one device call, then the fallback. */
    host.enum_result = false;
    dispatch::enum_adapters(&mut host, Some(7), 23);
    expect_only(
        &mut host,
        Call::EnumAdapters {
            callback: 7,
            param: 23,
        },
    );
    assert_eq!(host.fallbacks, [(7, 23, "Default".to_owned(), 0)]);
    host.fallbacks.clear();

    /* With the export installed, a NULL callback still stops before it. */
    host.enum_result = true;
    dispatch::enum_adapters(&mut host, None, 23);
    assert!(host.calls.is_empty());
    assert!(host.fallbacks.is_empty());
    assert_eq!(
        host.logs,
        [(
            400,
            Problem::NullAdapterCallback.message(Entry::EnumAdapters)
        )]
    );
}

#[test]
#[expect(clippy::too_many_lines, reason = "one block per characterized export")]
fn test_graphics_device_dispatch_forwarding() {
    let mut host = context_fixture();

    /* Every color-space value and pointer pair is forwarded unchanged. */
    let spaces = [0, 1, 2, 3, -1, 99];
    let textures = [None, Some(10), Some(11)];
    let zstencils = [None, Some(12)];
    for space in spaces {
        for texture in textures {
            for zstencil in zstencils {
                dispatch::set_render_target_with_color_space(&mut host, texture, zstencil, space);
                expect_only(
                    &mut host,
                    Call::SetRenderTargetWithColorSpace {
                        texture,
                        zstencil,
                        space,
                    },
                );
            }
        }
    }

    /* The getters return the backend's pointer, including NULL, once each. */
    for target in [None, Some(20), Some(21)] {
        host.render_target = target;
        assert_eq!(dispatch::get_render_target(&mut host), Some(target));
        expect_only(&mut host, Call::GetRenderTarget);
    }
    for target in [None, Some(22), Some(23)] {
        host.zstencil_target = target;
        assert_eq!(dispatch::get_zstencil_target(&mut host), Some(target));
        expect_only(&mut host, Call::GetZstencilTarget);
    }

    /* Both booleans keep their value; the getter returns the backend's. */
    for enable in [false, true] {
        dispatch::enable_framebuffer_srgb(&mut host, enable);
        expect_only(&mut host, Call::EnableFramebufferSrgb(enable));
        host.srgb_enabled = enable;
        assert_eq!(dispatch::framebuffer_srgb_enabled(&mut host), Some(enable));
        expect_only(&mut host, Call::FramebufferSrgbEnabled);
    }

    /* The monitor is forwarded as the caller's token, NULL included. */
    for monitor in [None, Some(30), Some(31)] {
        for result in [false, true] {
            host.hdr = result;
            assert_eq!(dispatch::is_monitor_hdr(&mut host, monitor), Some(result));
            expect_only(&mut host, Call::IsMonitorHdr(monitor));
        }
    }

    /* Stage texture forwards both handles, NULL included, unchanged. */
    for dst in [None, Some(40)] {
        for src in textures {
            dispatch::stage_texture(&mut host, dst, src);
            expect_only(&mut host, Call::StageTexture { dst, src });
        }
    }

    /* The color-space enum is returned unchanged, even out of range. */
    for space in spaces {
        host.color_space = space;
        assert_eq!(dispatch::get_color_space(&mut host), Some(space));
        expect_only(&mut host, Call::GetColorSpace);
    }

    /* Debug markers reach the device as (markername, color). */
    dispatch::debug_marker_begin(&mut host, Some(c"marker"), Some(50));
    expect_only(
        &mut host,
        Call::DebugMarkerBegin {
            markername: "marker".to_owned(),
            color: Some(50),
        },
    );

    /* A NULL markername becomes the literal "(null)"; the color is kept. */
    dispatch::debug_marker_begin(&mut host, None, Some(50));
    expect_only(
        &mut host,
        Call::DebugMarkerBegin {
            markername: "(null)".to_owned(),
            color: Some(50),
        },
    );

    /* A NULL color is passed through as NULL. */
    dispatch::debug_marker_begin(&mut host, Some(c"marker"), None);
    expect_only(
        &mut host,
        Call::DebugMarkerBegin {
            markername: "marker".to_owned(),
            color: None,
        },
    );
    dispatch::debug_marker_begin(&mut host, None, None);
    expect_only(
        &mut host,
        Call::DebugMarkerBegin {
            markername: "(null)".to_owned(),
            color: None,
        },
    );

    /* gs_debug_marker_begin_format's two pre-swap paths. */
    let formatted = CString::new("marker 42").unwrap();
    dispatch::debug_marker_begin(&mut host, Some(formatted.as_c_str()), Some(50));
    expect_only(
        &mut host,
        Call::DebugMarkerBegin {
            markername: "marker 42".to_owned(),
            color: Some(50),
        },
    );
    dispatch::debug_marker_begin(&mut host, None, Some(50));
    expect_only(
        &mut host,
        Call::DebugMarkerBegin {
            markername: "(null)".to_owned(),
            color: Some(50),
        },
    );

    dispatch::debug_marker_end(&mut host);
    expect_only(&mut host, Call::DebugMarkerEnd);

    /* cur_effect is returned by identity, with no device call. */
    host.effect = Some(60);
    assert_eq!(dispatch::get_effect(&mut host), Some(Some(60)));
    host.effect = None;
    assert_eq!(dispatch::get_effect(&mut host), Some(None));
    assert!(host.calls.is_empty());
    assert!(host.logs.is_empty());
}

#[test]
fn diagnostic_names_match_c() {
    let entries = [
        Entry::EnumAdapters,
        Entry::FramebufferSrgbEnabled,
        Entry::IsMonitorHdr,
        Entry::GetRenderTarget,
        Entry::GetZstencilTarget,
        Entry::SetRenderTargetWithColorSpace,
        Entry::EnableFramebufferSrgb,
        Entry::StageTexture,
        Entry::GetColorSpace,
        Entry::DebugMarkerBegin,
        Entry::DebugMarkerEnd,
        Entry::GetEffect,
    ];
    for entry in entries {
        assert_eq!(entry.c_name().to_bytes(), entry.name().as_bytes());
    }
    assert_eq!(GS_CS_SRGB, 0);
}
