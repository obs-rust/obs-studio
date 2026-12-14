//! Tier 1: the composition, the order of the calls that leave the item, and
//! the decisions of `update_item_transform()`, `item_needs_transform_update()`,
//! `scene_size_changed()`, `calc_cx()` and `calc_cy()`.
use obs_graphics::vec2::Vec2;
use obs_scene::bounds::BoundsType;
use obs_scene::bounds_place::{self, Crop, Placement};
use obs_scene::item_transform;
use obs_scene::item_transform_update::{self as core, Computed, Host, Log, Scene, State};
use obs_scene::transform_update::Size;

/// Every call a [`Host`] method makes, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    State,
    Apply,
    CanvasScale,
    PosToAbsolute,
    BoundsToAbsolute,
    SourceSize,
    DeferUpdate,
    UpdateTransform,
    ClearUpdateTransform,
    Lock,
    Unlock,
    Signal,
    Log(Log),
}

/// One item's worth of state and the calls it saw.
#[derive(Debug)]
struct Mock {
    state: State,
    size: Size,
    canvas_scale: Vec2,
    position: Vec2,
    bounds_absolute: Vec2,
    defer: i64,
    updated: bool,
    calls: Vec<Call>,
    applied: Vec<Computed>,
}

impl Host for Mock {
    fn state(&mut self) -> State {
        self.calls.push(Call::State);
        self.state
    }
    fn apply(&mut self, computed: Computed) {
        self.calls.push(Call::Apply);
        // The C writes each field as it goes; the fields State carries are
        // written back so a later read sees them.
        self.state.crop = computed.crop;
        self.state.bounds_crop = computed.bounds_crop;
        self.state.last_size = computed.last_size;
        self.applied.push(computed);
    }
    fn canvas_scale(&mut self) -> Vec2 {
        self.calls.push(Call::CanvasScale);
        self.canvas_scale
    }
    fn pos_to_absolute(&mut self) -> Vec2 {
        self.calls.push(Call::PosToAbsolute);
        self.position
    }
    fn bounds_to_absolute(&mut self) -> Vec2 {
        self.calls.push(Call::BoundsToAbsolute);
        self.bounds_absolute
    }
    fn source_size(&mut self) -> Size {
        self.calls.push(Call::SourceSize);
        self.size
    }
    fn defer_update(&mut self) -> i64 {
        self.calls.push(Call::DeferUpdate);
        self.defer
    }
    fn update_transform(&mut self) -> bool {
        self.calls.push(Call::UpdateTransform);
        self.updated
    }
    fn clear_update_transform(&mut self) {
        self.calls.push(Call::ClearUpdateTransform);
        self.updated = false;
    }
    fn lock(&mut self) {
        self.calls.push(Call::Lock);
    }
    fn unlock(&mut self) {
        self.calls.push(Call::Unlock);
    }
    fn signal(&mut self) {
        self.calls.push(Call::Signal);
    }
    fn log(&mut self, log: Log) {
        self.calls.push(Call::Log(log));
    }
}

/// A scene that keeps its size and the one its last render saw.
struct MockScene {
    size: Size,
    last: Size,
}

impl Scene for MockScene {
    fn size(&mut self) -> Size {
        self.size
    }
    fn last_size(&mut self) -> Size {
        self.last
    }
    fn set_last_size(&mut self, size: Size) {
        self.last = size;
    }
}

/// A default item: no crop, no bounds, a unit scale, at the origin.
fn item() -> State {
    State {
        crop: Crop {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        bounds_crop: Crop {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        last_size: Size::new(0, 0),
        absolute_coordinates: false,
        is_scene: false,
        pos: Vec2::new(0.0, 0.0),
        scale: Vec2::new(1.0, 1.0),
        bounds: Vec2::new(0.0, 0.0),
        bounds_type: 0,
        bounds_align: 0,
        crop_to_bounds: false,
        align: 0,
        rot: 0.0,
    }
}

fn mock(state: State) -> Mock {
    Mock {
        state,
        size: Size::new(1920, 1080),
        canvas_scale: Vec2::new(1.0, 1.0),
        position: Vec2::new(0.0, 0.0),
        bounds_absolute: Vec2::new(0.0, 0.0),
        defer: 0,
        updated: false,
        calls: Vec::new(),
        applied: Vec::new(),
    }
}

#[test]
fn deferred_item_reads_and_writes_nothing() {
    for defer in [1, 2, i64::MAX] {
        let mut host = mock(item());
        host.defer = defer;
        core::update(&mut host, true);
        assert_eq!(host.calls, [Call::DeferUpdate], "defer={defer}");
        assert!(host.applied.is_empty());
        assert_eq!(host.state.last_size, Size::new(0, 0));
    }
}
#[test]
fn update_composes_under_the_lock_and_signals_after_unlocking() {
    let mut host = mock(item());
    host.canvas_scale = Vec2::new(2.0, 2.0);
    host.position = Vec2::new(10.0, 20.0);
    core::update(&mut host, true);
    assert_eq!(
        host.calls,
        [
            Call::DeferUpdate,
            Call::SourceSize,
            Call::Lock,
            Call::State,
            Call::CanvasScale,
            Call::PosToAbsolute,
            Call::Log(Log::Source),
            Call::Log(Log::DrawTransform),
            Call::Log(Log::BoxTransform),
            Call::Apply,
            Call::Unlock,
            Call::Signal,
            Call::ClearUpdateTransform,
        ]
    );

    // 1920x1080 at scale 2, centered: origin (1920, 1080), draw matrix from
    // the canvas scale; the box from the source's own size at the same
    // scale around the box origin.
    let computed = host.applied[0];
    assert_eq!(computed.last_size, Size::new(1920, 1080));
    assert_eq!(computed.output_scale, Vec2::new(2.0, 2.0));
    assert_eq!(computed.box_scale, Vec2::new(3840.0, 2160.0));
    assert_eq!(
        computed.draw_transform,
        item_transform::matrix(
            Vec2::new(2.0, 2.0),
            Vec2::new(1920.0, 1080.0),
            0.0,
            Vec2::new(10.0, 20.0)
        )
    );
    assert_eq!(
        computed.box_transform,
        item_transform::matrix(
            Vec2::new(3840.0, 2160.0),
            Vec2::new(1920.0, 1080.0),
            0.0,
            Vec2::new(10.0, 20.0)
        )
    );
    assert_eq!(host.state.last_size, Size::new(1920, 1080));
}

#[test]
fn update_without_texture_keeps_the_flag() {
    let mut host = mock(item());
    host.updated = true;
    core::update(&mut host, false);
    assert_eq!(host.calls.last(), Some(&Call::Signal));
    assert!(!host.calls.contains(&Call::ClearUpdateTransform));
    assert!(host.updated);
}

#[test]
fn absolute_coordinates_skip_the_canvas_conversions() {
    let mut state = item();
    state.absolute_coordinates = true;
    state.scale = Vec2::new(3.0, 4.0);
    state.pos = Vec2::new(-5.0, 7.0);
    let mut host = mock(state);
    core::update(&mut host, false);
    assert!(!host.calls.contains(&Call::CanvasScale));
    assert!(!host.calls.contains(&Call::PosToAbsolute));
    let computed = host.applied[0];
    assert_eq!(computed.output_scale, Vec2::new(3.0, 4.0));
    assert_eq!(
        computed.draw_transform,
        item_transform::matrix(
            Vec2::new(3.0, 4.0),
            Vec2::new(2880.0, 2160.0),
            0.0,
            Vec2::new(-5.0, 7.0)
        )
    );
}

#[test]
fn alignment_moves_both_origins() {
    // OBS_ALIGN_LEFT | OBS_ALIGN_TOP: no shift at all.
    let mut state = item();
    state.align = bounds_place::LEFT | bounds_place::TOP;
    let mut host = mock(state);
    core::update(&mut host, false);
    let computed = host.applied[0];
    assert_eq!(
        computed.draw_transform,
        item_transform::matrix(
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 0.0),
            0.0,
            Vec2::new(0.0, 0.0)
        )
    );
    assert_eq!(
        computed.box_transform,
        item_transform::matrix(
            Vec2::new(1920.0, 1080.0),
            Vec2::new(0.0, 0.0),
            0.0,
            Vec2::new(0.0, 0.0)
        )
    );
}

#[test]
fn rotation_reaches_both_matrices() {
    let mut state = item();
    state.rot = 90.0;
    let mut host = mock(state);
    core::update(&mut host, false);
    let computed = host.applied[0];
    assert_eq!(
        computed.draw_transform,
        item_transform::matrix(
            Vec2::new(1.0, 1.0),
            Vec2::new(960.0, 540.0),
            90.0,
            Vec2::new(0.0, 0.0)
        )
    );
    assert_eq!(
        computed.box_transform,
        item_transform::matrix(
            Vec2::new(1920.0, 1080.0),
            Vec2::new(960.0, 540.0),
            90.0,
            Vec2::new(0.0, 0.0)
        )
    );
}

#[test]
fn no_bounds_scales_the_cropped_size_and_truncates() {
    let mut state = item();
    state.crop.left = 20;
    state.crop.right = 4;
    let mut host = mock(state);
    // A relative item's scale is the canvas conversion's, not its own field.
    host.canvas_scale = Vec2::new(0.5, 0.25);
    host.size = Size::new(1920, 1080);
    core::update(&mut host, false);
    let computed = host.applied[0];
    // 1920 - 24 = 1896 left, at half: 948; 1080 at a quarter: 270.
    assert_eq!(computed.crop, state.crop);
    assert_eq!(computed.output_scale, Vec2::new(0.5, 0.25));
    assert_eq!(
        computed.box_scale,
        item_transform::box_scale(Vec2::new(0.5, 0.25), 1896, 1080)
    );
    assert_eq!(
        computed.draw_transform,
        item_transform::matrix(
            Vec2::new(0.5, 0.25),
            Vec2::new(474.0, 135.0),
            0.0,
            Vec2::new(0.0, 0.0)
        )
    );
}

#[test]
fn a_flipped_scale_wraps_through_int32() {
    let mut host = mock(item());
    host.canvas_scale = Vec2::new(-0.5, 1.0);
    core::update(&mut host, false);
    let computed = host.applied[0];
    // (uint32_t)(int32_t)(1920.0f * -0.5f) is 0xFFFFFC40; the origin is
    // half of that as a signed int, so the item keeps its place.
    let cx = 0xFFFF_FC40_u32 as i32;
    assert_eq!(
        computed.draw_transform,
        item_transform::matrix(
            Vec2::new(-0.5, 1.0),
            Vec2::new((cx / 2) as f32, 540.0),
            0.0,
            Vec2::new(0.0, 0.0)
        )
    );
}

#[test]
fn bounds_place_the_item_and_the_box() {
    for kind in [
        BoundsType::Stretch,
        BoundsType::ScaleInner,
        BoundsType::ScaleOuter,
        BoundsType::ScaleToWidth,
        BoundsType::ScaleToHeight,
        BoundsType::MaxOnly,
    ] {
        let mut state = item();
        state.bounds_type = kind as i32;
        state.bounds = Vec2::new(640.0, 480.0);
        state.bounds_align = bounds_place::RIGHT | bounds_place::BOTTOM;
        let mut host = mock(state);
        host.position = Vec2::new(1.0, 2.0);
        host.bounds_absolute = Vec2::new(400.0, 300.0);
        core::update(&mut host, false);

        let expected = bounds_place::bounds_place(
            kind,
            Vec2::new(400.0, 300.0),
            Placement {
                origin: Vec2::new(0.0, 0.0),
                scale: Vec2::new(1.0, 1.0),
                cx: 1920,
                cy: 1080,
                crop: state.bounds_crop,
            },
            state.bounds_align,
            state.crop_to_bounds,
        );
        let computed = host.applied[0];
        // calculate_bounds_data() aligns the placement's own origin with the
        // placed size, which is the canvas size the placement returned.
        let origin = bounds_place::add_alignment(
            expected.origin,
            state.align,
            expected.cx as i32,
            expected.cy as i32,
        );
        assert_eq!(computed.output_scale, expected.scale, "{kind:?}");
        assert_eq!(computed.bounds_crop, expected.crop, "{kind:?}");
        assert_eq!(
            computed.draw_transform,
            item_transform::matrix(expected.scale, origin, state.rot, Vec2::new(1.0, 2.0)),
            "{kind:?}"
        );
        // `calculate_bounds_data()` uses the placement's canvas size for the
        // box, and the bounds themselves as the box scale.
        assert_eq!(computed.box_scale, Vec2::new(400.0, 300.0), "{kind:?}");
        assert_eq!(
            computed.box_transform,
            item_transform::matrix(
                Vec2::new(400.0, 300.0),
                bounds_place::add_alignment(Vec2::new(0.0, 0.0), state.align, 400, 300),
                state.rot,
                Vec2::new(1.0, 2.0)
            ),
            "{kind:?}"
        );
    }
}

#[test]
fn absolute_bounds_skip_the_conversion() {
    let mut state = item();
    state.absolute_coordinates = true;
    state.bounds_type = BoundsType::Stretch as i32;
    state.bounds = Vec2::new(400.0, 300.0);
    let mut host = mock(state);
    core::update(&mut host, false);
    assert!(!host.calls.contains(&Call::BoundsToAbsolute));
    let computed = host.applied[0];
    assert_eq!(
        computed.output_scale,
        Vec2::new(400.0 / 1920.0, 300.0 / 1080.0)
    );
    assert_eq!(computed.box_scale, Vec2::new(400.0, 300.0));
}

#[test]
fn crop_to_bounds_crops_only_the_covering_kinds() {
    // On a 1920x1080 canvas the placement crops only where a covering kind
    // overflows a dimension: ScaleOuter and ScaleToHeight grow the width past
    // 640, ScaleToWidth grows the height past 100, and an exact fit or a kind
    // that fits inside has nothing to crop.
    for (kind, bounds, crops) in [
        (BoundsType::ScaleOuter, [640.0, 640.0], true),
        (BoundsType::ScaleOuter, [1920.0, 1080.0], false),
        (BoundsType::ScaleToWidth, [640.0, 100.0], true),
        (BoundsType::ScaleToWidth, [640.0, 640.0], false),
        (BoundsType::ScaleToHeight, [640.0, 640.0], true),
        (BoundsType::ScaleToHeight, [1000.0, 540.0], false),
        (BoundsType::ScaleInner, [640.0, 640.0], false),
        (BoundsType::Stretch, [640.0, 640.0], false),
        (BoundsType::MaxOnly, [640.0, 640.0], false),
    ] {
        let mut state = item();
        state.bounds_type = kind as i32;
        state.bounds = Vec2::new(bounds[0], bounds[1]);
        state.crop_to_bounds = true;
        let mut host = mock(state);
        host.bounds_absolute = Vec2::new(bounds[0], bounds[1]);
        core::update(&mut host, false);
        let computed = host.applied[0];
        let cropped = computed.bounds_crop
            != (Crop {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            });
        assert_eq!(cropped, crops, "{kind:?}");
    }
}

#[test]
fn a_nested_scene_rescales_its_crop() {
    let mut state = item();
    state.is_scene = true;
    state.crop.left = 10;
    state.crop.top = 5;
    state.last_size = Size::new(960, 540);
    let mut host = mock(state);
    host.size = Size::new(1920, 1080);
    core::update(&mut host, true);
    let computed = host.applied[0];
    assert_eq!(computed.crop.left, 20);
    assert_eq!(computed.crop.top, 10);
    assert_eq!(computed.last_size, Size::new(1920, 1080));

    // Without `update_tex` (or for a source that is not a scene) the crop is
    // the item's own.
    for (update_tex, is_scene) in [(false, true), (true, false)] {
        let mut state = item();
        state.is_scene = is_scene;
        state.crop.left = 10;
        state.last_size = Size::new(960, 540);
        let mut host = mock(state);
        core::update(&mut host, update_tex);
        assert_eq!(host.applied[0].crop.left, 10, "{update_tex} {is_scene}");
    }
}

#[test]
fn cropped_size_of_the_edges() {
    let mut state = item();
    assert_eq!(core::cropped_width(&state, 0), 0);
    assert_eq!(core::cropped_width(&state, u32::MAX), u32::MAX);
    assert_eq!(core::cropped_height(&state, 0), 0);
    assert_eq!(core::cropped_height(&state, u32::MAX), u32::MAX);

    // The crop is the four numbers summed in 64 bits: a negative sum, or one
    // past the size, leaves 2; a negative side the other side makes up for
    // is subtracted.
    state.crop.left = 4;
    state.crop.right = 6;
    assert_eq!(core::cropped_width(&state, 10), 0);
    assert_eq!(core::cropped_width(&state, 9), 2);
    state.crop.left = -2;
    state.crop.right = 5;
    assert_eq!(core::cropped_width(&state, 10), 7);
    state.crop.left = -2;
    state.crop.right = 0;
    assert_eq!(core::cropped_width(&state, 10), 2);

    // The bounds crop joins the item's own.
    state.crop.left = 0;
    state.crop.right = 0;
    state.bounds_crop.left = 1;
    state.bounds_crop.right = 2;
    assert_eq!(core::cropped_width(&state, 10), 7);
    assert_eq!(core::cropped_height(&state, 10), 10);
    state.bounds_crop.top = 4;
    state.bounds_crop.bottom = 6;
    assert_eq!(core::cropped_height(&state, 10), 0);
    assert_eq!(core::cropped_height(&state, 9), 2);
}

#[test]
fn needs_update_reads_the_source_size_only_for_a_clear_flag() {
    let mut host = mock(item());
    host.state.last_size = Size::new(1920, 1080);
    host.size = Size::new(1920, 1080);

    assert!(!core::needs_update(&mut host, false));
    assert_eq!(
        host.calls,
        [Call::UpdateTransform, Call::SourceSize, Call::State]
    );

    // The flag decides alone.
    host.calls.clear();
    host.updated = true;
    assert!(core::needs_update(&mut host, false));
    assert_eq!(host.calls, [Call::UpdateTransform, Call::State]);

    // A source size that is not the last transform's, each dimension on its
    // own.
    for (width, height) in [(1921, 1080), (1920, 1081)] {
        host.calls.clear();
        host.updated = false;
        host.size = Size::new(width, height);
        assert!(core::needs_update(&mut host, false), "{width}x{height}");
    }

    // A new scene size.
    host.size = Size::new(1920, 1080);
    assert!(core::needs_update(&mut host, true));
}

#[test]
fn scene_size_changes_only_when_the_render_has_not_seen_it() {
    let mut scene = MockScene {
        size: Size::new(1920, 1080),
        last: Size::new(0, 0),
    };
    assert!(core::scene_size_changed(&mut scene));
    assert_eq!(scene.last, Size::new(1920, 1080));
    assert!(!core::scene_size_changed(&mut scene));
    assert_eq!(scene.last, Size::new(1920, 1080));

    for (width, height) in [(1921, 1080), (1920, 1081), (0, 0)] {
        scene.size = Size::new(width, height);
        assert!(core::scene_size_changed(&mut scene), "{width}x{height}");
        assert_eq!(scene.last, Size::new(width, height));
    }
}
