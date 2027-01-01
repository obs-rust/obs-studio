//! `obs_scene_add_internal()` over the private adapter
//! `libobs/obs-scenes-add-internal-fields.c.h`, which keeps the allocation,
//! the item's defaults, the scene's and source's fields, the actions mutex,
//! the logs, the list fields and the libobs calls in C. No layout is
//! mirrored: the scenes, items, sources and the mutex context stay opaque.
use super::item_parent_getter::peek;
use crate::add_internal::{self, AddInternal};
use crate::kind;
use core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_scene_add_internal_now() -> u64;
    fn obs_scene_add_internal_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_scene_add_internal_log_null_source();
    fn obs_scene_add_internal_source_removed(source: *const c_void) -> bool;
    fn obs_scene_add_internal_log_removed_source();
    fn obs_scene_add_internal_mutex_init(ctx: *mut c_void) -> bool;
    fn obs_scene_add_internal_log_mutex_failed();
    fn obs_scene_add_internal_scene_source(scene: *const c_void) -> *mut c_void;
    fn obs_scene_add_internal_add_active_child(parent: *mut c_void, child: *mut c_void) -> bool;
    fn obs_scene_add_internal_log_recursion();
    fn obs_scene_add_internal_mutex_destroy(ctx: *mut c_void);
    fn obs_scene_add_internal_source_release(source: *mut c_void);
    fn obs_scene_add_internal_assign_next_id(scene: *mut c_void, item: *mut c_void);
    fn obs_scene_add_internal_item_alloc(
        ctx: *mut c_void,
        scene: *mut c_void,
        source: *mut c_void,
        id: i64,
    ) -> *mut c_void;
    fn obs_scene_add_internal_source_id(source: *const c_void) -> *const c_char;
    fn obs_scene_add_internal_set_kind(item: *mut c_void, is_group: bool, is_scene: bool);
    fn obs_scene_add_internal_scene_absolute(scene: *const c_void) -> bool;
    fn obs_scene_add_internal_set_absolute(item: *mut c_void, absolute: bool);
    fn obs_scene_add_internal_scene_dimensions(item: *const c_void, x: *mut f32, y: *mut f32);
    fn obs_scene_add_internal_set_scale_ref(item: *mut c_void, x: f32, y: f32);
    fn obs_scene_add_internal_pos_from_absolute(item: *mut c_void);
    fn obs_scene_add_internal_source_has_audio(source: *mut c_void) -> bool;
    fn obs_scene_add_internal_set_visible(item: *mut c_void, visible: bool);
    fn obs_scene_add_internal_push_show_action(item: *mut c_void, timestamp: u64);
    fn obs_scene_add_internal_full_lock(scene: *mut c_void);
    fn obs_scene_add_internal_full_unlock(scene: *mut c_void);
    fn obs_scene_add_internal_first_item(scene: *const c_void) -> *mut c_void;
    fn obs_scene_add_internal_set_first_item(scene: *mut c_void, item: *mut c_void);
    fn obs_scene_add_internal_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_add_internal_set_next(item: *mut c_void, next: *mut c_void);
    fn obs_scene_add_internal_set_prev(item: *mut c_void, prev: *mut c_void);
    fn obs_scene_add_internal_scene_private(scene: *const c_void) -> bool;
    fn obs_scene_add_internal_source_name(source: *const c_void) -> *const c_char;
    fn obs_scene_add_internal_init_hotkeys(
        scene: *mut c_void,
        item: *mut c_void,
        name: *const c_char,
    );
    fn obs_scene_add_internal_connect_rename(source: *mut c_void, item: *mut c_void);
}

/// The scene the item is added to.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene(*mut c_void);

/// A source (the one passed may be NULL).
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// A scene item.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A source's name, passed through.
#[derive(Clone, Copy)]
struct Name(*const c_char);

/// The adapter, with the wrapper's mutex context.
struct Live {
    ctx: *mut c_void,
}

fn item(ptr: *mut c_void) -> Option<Item> {
    (!ptr.is_null()).then_some(Item(ptr))
}

fn ptr(item: Option<Item>) -> *mut c_void {
    item.map_or(core::ptr::null_mut(), |i| i.0)
}

// SAFETY (every call below): the scene is the live one the caller passed,
// as in the original; a source is the one passed (only to
// obs_source_get_ref(), which takes NULL) or the reference that call gave;
// an item is the new one or one of the scene's, read from its list under
// the scene's full lock; the context is the wrapper's, live for the call.
impl AddInternal for Live {
    type Scene = Scene;
    type Source = Source;
    type Item = Item;
    type Name = Name;

    fn now(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_now() }
    }

    fn source_get_ref(&mut self, source: Source) -> Option<Source> {
        // SAFETY: see the impl; NULL is allowed.
        let got = unsafe { obs_scene_add_internal_get_ref(source.0) };
        (!got.is_null()).then_some(Source(got))
    }

    fn log_null_source(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_log_null_source() }
    }

    fn source_removed(&mut self, source: Source) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_source_removed(source.0) }
    }

    fn log_removed_source(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_log_removed_source() }
    }

    fn mutex_init(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_mutex_init(self.ctx) }
    }

    fn log_mutex_failed(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_log_mutex_failed() }
    }

    fn scene_source(&mut self, scene: Scene) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_scene_add_internal_scene_source(scene.0) })
    }

    fn add_active_child(&mut self, parent: Source, child: Source) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_add_active_child(parent.0, child.0) }
    }

    fn log_recursion(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_log_recursion() }
    }

    fn mutex_destroy(&mut self) {
        // SAFETY: see the impl; the mutex was initialized.
        unsafe { obs_scene_add_internal_mutex_destroy(self.ctx) }
    }

    fn source_release(&mut self, source: Source) {
        // SAFETY: see the impl; the reference is the one taken.
        unsafe { obs_scene_add_internal_source_release(source.0) }
    }

    fn assign_next_id(&mut self, scene: Scene, of: Item) {
        // SAFETY: see the impl; the lock is held.
        unsafe { obs_scene_add_internal_assign_next_id(scene.0, of.0) }
    }

    fn item_alloc(&mut self, scene: Scene, source: Source, id: i64) -> Item {
        // SAFETY: see the impl; the mutex was initialized.
        let item = unsafe { obs_scene_add_internal_item_alloc(self.ctx, scene.0, source.0, id) };
        // SAFETY: a new item no other thread sees yet, its slot NULL; the
        // state starts it visible with one active reference (#7704).
        unsafe { super::item_state::create(item) };
        Item(item)
    }

    fn source_kind(&mut self, source: Source) -> (bool, bool) {
        // SAFETY: see the impl.
        let id = unsafe { obs_scene_add_internal_source_id(source.0) };
        // SAFETY: a registered type's id is a NUL-terminated string that
        // lives as long as the type; NULL is no id.
        let id = (!id.is_null()).then(|| unsafe { CStr::from_ptr(id) }.to_bytes());
        (kind::is_group(id), kind::is_scene(id))
    }

    fn set_kind(&mut self, item: Item, is_group: bool, is_scene: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_set_kind(item.0, is_group, is_scene) }
    }

    fn scene_absolute(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_scene_absolute(scene.0) }
    }

    fn set_absolute(&mut self, item: Item, absolute: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_set_absolute(item.0, absolute) }
    }

    fn scene_dimensions(&mut self, item: Item) -> (f32, f32) {
        let (mut x, mut y) = (0.0f32, 0.0f32);
        // SAFETY: see the impl; both out pointers are live locals.
        unsafe { obs_scene_add_internal_scene_dimensions(item.0, &mut x, &mut y) };
        (x, y)
    }

    fn set_scale_ref(&mut self, item: Item, x: f32, y: f32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_set_scale_ref(item.0, x, y) }
    }

    fn pos_from_absolute(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_pos_from_absolute(item.0) }
    }

    fn source_has_audio(&mut self, source: Source) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_source_has_audio(source.0) }
    }

    fn set_visible(&mut self, item: Item, visible: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_set_visible(item.0, visible) }
    }

    fn push_show_action(&mut self, item: Item, timestamp: u64) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_push_show_action(item.0, timestamp) }
    }

    fn full_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_full_lock(scene.0) }
    }

    fn full_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the lock is held.
        unsafe { obs_scene_add_internal_full_unlock(scene.0) }
    }

    fn parent(&mut self, item: Item) -> Option<Scene> {
        // SAFETY: see the impl; the scene's full lock is held.
        let scene = unsafe { peek(item.0) };
        (!scene.is_null()).then_some(Scene(scene))
    }

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        item(unsafe { obs_scene_add_internal_first_item(scene.0) })
    }

    fn set_first_item(&mut self, scene: Scene, new: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_set_first_item(scene.0, new.0) }
    }

    fn next(&mut self, of: Item) -> Option<Item> {
        // SAFETY: see the impl.
        item(unsafe { obs_scene_add_internal_next(of.0) })
    }

    fn set_next(&mut self, of: Item, next: Option<Item>) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_set_next(of.0, ptr(next)) }
    }

    fn set_prev(&mut self, of: Item, prev: Option<Item>) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_set_prev(of.0, ptr(prev)) }
    }

    fn scene_private(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_scene_private(scene.0) }
    }

    fn source_name(&mut self, source: Source) -> Name {
        // SAFETY: see the impl.
        Name(unsafe { obs_scene_add_internal_source_name(source.0) })
    }

    fn init_hotkeys(&mut self, scene: Scene, of: Item, name: Name) {
        // SAFETY: see the impl; the name is the source's, live for the call.
        unsafe { obs_scene_add_internal_init_hotkeys(scene.0, of.0, name.0) }
    }

    fn connect_rename(&mut self, source: Source, of: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_add_internal_connect_rename(source.0, of.0) }
    }
}

/// `obs_scene_add_internal(scene, source, insert_after, id)`: hidden
/// (`rust-hidden.d`); the static `obs_scene_add_internal()` of
/// `obs-scenes-add-internal-fields.c.h` calls it with its mutex context for
/// `obs_scene_add()`, `obs_scene_add_group2()`, `obs_scene_insert_group()`,
/// `obs_sceneitem_group_ungroup()` and `scene_load_item()`.
///
/// # Safety
/// `ctx` must be the wrapper's live context; `scene` NULL or a live scene;
/// `source` NULL or a live source; `insert_after` NULL or a live item of
/// `scene`, as in the original.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_add_internal_run(
    ctx: *mut c_void,
    scene: *mut c_void,
    source: *mut c_void,
    insert_after: *mut c_void,
    id: i64,
) -> *mut c_void {
    let scene = (!scene.is_null()).then_some(Scene(scene));
    ptr(add_internal::add_internal(
        &mut Live { ctx },
        scene,
        Source(source),
        item(insert_after),
        id,
    ))
}
