//! Safe core for `libobs/obs-properties.c`.
//!
//! A properties set ([`PropsRc`]) owns its properties ([`PropRc`]) in
//! insertion order, and a group property owns its content set. Parents are
//! `Weak` links, so there are no cycles. Callbacks are stored here as data;
//! the C ABI layer calls them, never while a `RefCell` is borrowed, because
//! plugin callbacks look up, change, add and remove properties.
//!
//! Enum-typed fields hold the raw C values: C stores whatever `int` the
//! caller passes, and the getters return it unchanged.

use std::cell::RefCell;
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::ffi::{CStr, CString, c_void};
use std::hash::{BuildHasher, Hasher};
use std::rc::{Rc, Weak};
use std::sync::OnceLock;

/// Minimum direct item count before allocating a hash index for O(1) lookups.
/// Tiny property sets (<= 4 items) avoid the HashMap allocation altogether.
const INDEX_THRESHOLD: usize = 4;
const HASH_K: u64 = 0x517c_c1b7_2722_0a95;

#[derive(Clone, Copy, Debug)]
struct FastBuildHasher(u64);

impl FastBuildHasher {
    fn new() -> Self {
        static SEED: OnceLock<u64> = OnceLock::new();
        Self(*SEED.get_or_init(|| RandomState::new().hash_one(0u64)))
    }
}

struct FastHasher {
    state: u64,
}

impl BuildHasher for FastBuildHasher {
    type Hasher = FastHasher;

    #[inline]
    fn build_hasher(&self) -> Self::Hasher {
        FastHasher { state: self.0 }
    }
}

impl FastHasher {
    #[inline]
    fn mix(&mut self, word: u64) {
        self.state = (self.state.rotate_left(5) ^ word).wrapping_mul(HASH_K);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.state ^ (self.state >> 33)
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rem) = bytes.as_chunks::<8>();
        for &chunk in chunks {
            self.mix(u64::from_le_bytes(chunk));
        }
        if !rem.is_empty() {
            let mut buf = [0u8; 8];
            buf[..rem.len()].copy_from_slice(rem);
            self.mix(u64::from_le_bytes(buf) ^ (bytes.len() as u64));
        }
    }
}

#[cfg(debug_assertions)]
thread_local! {
    static LINEAR_SCAN_STEPS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static DESTROY_SHIFTS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static TEMP_VEC_CLONES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[inline]
fn record_linear_scan_step() {
    #[cfg(debug_assertions)]
    LINEAR_SCAN_STEPS.with(|n| n.set(n.get() + 1));
}

#[inline]
fn record_temp_vec_clone() {
    #[cfg(debug_assertions)]
    TEMP_VEC_CLONES.with(|n| n.set(n.get() + 1));
}

/// How many linear `items` scan steps this thread executed in debug builds
/// (`#6576` regression counter; 0 in release builds).
#[doc(hidden)]
pub fn linear_scan_steps() -> u64 {
    #[cfg(debug_assertions)]
    return LINEAR_SCAN_STEPS.with(std::cell::Cell::get);
    #[cfg(not(debug_assertions))]
    0
}

/// How many elements `destroy` shifted via `remove(0)` on this thread in debug
/// builds (`#6576` regression counter; 0 in release builds).
#[doc(hidden)]
pub fn destroy_shift_count() -> u64 {
    #[cfg(debug_assertions)]
    return DESTROY_SHIFTS.with(std::cell::Cell::get);
    #[cfg(not(debug_assertions))]
    0
}

/// How many temporary `Vec` clones `obs-properties` allocated in hot traversals
/// and group checks on this thread in debug builds (`#6576` regression counter;
/// 0 in release builds).
#[doc(hidden)]
pub fn temp_vec_clone_count() -> u64 {
    #[cfg(debug_assertions)]
    return TEMP_VEC_CLONES.with(std::cell::Cell::get);
    #[cfg(not(debug_assertions))]
    0
}

pub type PropsRc = Rc<RefCell<Props>>;
pub type PropRc = Rc<RefCell<Prop>>;

/// `obs_property_modified_t`.
pub type ModifiedFn =
    unsafe extern "C" fn(props: *mut c_void, p: *mut c_void, settings: *mut c_void) -> bool;
/// `obs_property_modified2_t`.
pub type Modified2Fn = unsafe extern "C" fn(
    priv_: *mut c_void,
    props: *mut c_void,
    p: *mut c_void,
    settings: *mut c_void,
) -> bool;
/// `obs_property_clicked_t`.
pub type ClickedFn =
    unsafe extern "C" fn(props: *mut c_void, p: *mut c_void, data: *mut c_void) -> bool;
/// The `destroy` callback of `obs_properties_set_param`.
pub type DestroyFn = unsafe extern "C" fn(param: *mut c_void);

/// A param and its destroy callback, to be called by the C ABI layer.
pub type PendingDestroy = (usize, DestroyFn);

pub mod ty {
    pub const INVALID: i32 = 0;
    pub const BOOL: i32 = 1;
    pub const INT: i32 = 2;
    pub const FLOAT: i32 = 3;
    pub const TEXT: i32 = 4;
    pub const PATH: i32 = 5;
    pub const LIST: i32 = 6;
    pub const COLOR: i32 = 7;
    pub const BUTTON: i32 = 8;
    pub const FONT: i32 = 9;
    pub const EDITABLE_LIST: i32 = 10;
    pub const FRAME_RATE: i32 = 11;
    pub const GROUP: i32 = 12;
    pub const COLOR_ALPHA: i32 = 13;
}

pub const COMBO_FORMAT_INVALID: i32 = 0;
pub const COMBO_FORMAT_INT: i32 = 1;
pub const COMBO_FORMAT_FLOAT: i32 = 2;
pub const COMBO_FORMAT_STRING: i32 = 3;
pub const COMBO_FORMAT_BOOL: i32 = 4;
pub const COMBO_TYPE_INVALID: i32 = 0;
pub const COMBO_TYPE_EDITABLE: i32 = 1;
pub const PATH_FILE: i32 = 0;
pub const PATH_FILE_SAVE: i32 = 1;
pub const PATH_DIRECTORY: i32 = 2;
pub const TEXT_DEFAULT: i32 = 0;
pub const TEXT_INFO_NORMAL: i32 = 0;
pub const NUMBER_SCROLLER: i32 = 0;
pub const NUMBER_SLIDER: i32 = 1;
pub const EDITABLE_LIST_TYPE_STRINGS: i32 = 0;
/// `obs_property_group_type`'s value for a non-group: C returns
/// `OBS_COMBO_INVALID`, the list enum's 0.
pub const COMBO_INVALID: i32 = 0;
pub const BUTTON_DEFAULT: i32 = 0;

/// `struct media_frames_per_second`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fps {
    pub numerator: u32,
    pub denominator: u32,
}

#[derive(Debug, Default)]
pub struct Number<T> {
    pub min: T,
    pub max: T,
    pub step: T,
    pub kind: i32,
    pub suffix: Option<CString>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(Option<CString>),
    Int(i64),
    Float(f64),
    Bool(bool),
}

#[derive(Debug)]
pub struct ListItem {
    pub name: Option<CString>,
    pub disabled: bool,
    pub value: Value,
}

#[derive(Debug)]
pub enum Data {
    None,
    Int(Number<i32>),
    Float(Number<f64>),
    Text {
        kind: i32,
        monospace: bool,
        info_kind: i32,
        info_word_wrap: bool,
    },
    Path {
        kind: i32,
        filter: Option<CString>,
        default_path: Option<CString>,
    },
    List {
        items: Vec<ListItem>,
        kind: i32,
        format: i32,
    },
    EditableList {
        kind: i32,
        filter: Option<CString>,
        default_path: Option<CString>,
    },
    Button {
        callback: Option<ClickedFn>,
        kind: i32,
        url: Option<CString>,
    },
    FrameRate {
        options: Vec<(Option<CString>, Option<CString>)>,
        ranges: Vec<(Fps, Fps)>,
    },
    Group {
        kind: i32,
        content: PropsRc,
    },
}

#[derive(Debug)]
pub struct Props {
    pub param: usize,
    pub destroy: Option<DestroyFn>,
    pub flags: u32,
    pub items: VecDeque<PropRc>,
    /// Number of items popped from the front of `items`, so `Prop::pos` hints
    /// stay O(1) valid across front pops without updating siblings.
    front_removed: usize,
    /// Lazy O(1) name -> property index for direct items of this set.
    /// `None` while `items.len() <= INDEX_THRESHOLD`; populated and kept in
    /// sync once the set grows past the threshold.
    index: Option<HashMap<Rc<CStr>, PropRc, FastBuildHasher>>,
    /// Direct child group properties (`(group_prop, content_set)`) in insertion
    /// order so flat sets allocate nothing and grouped sets recurse only into
    /// actual groups instead of scanning non-group items.
    groups: Vec<(PropRc, PropsRc)>,
    /// The group property whose content this set is.
    pub parent: Weak<RefCell<Prop>>,
}

impl Props {
    fn get_direct(&self, name: &CStr) -> Option<PropRc> {
        if let Some(index) = &self.index {
            return index.get(name).cloned();
        }
        self.items
            .iter()
            .find(|p| {
                record_linear_scan_step();
                p.borrow().name.as_ref() == name
            })
            .cloned()
    }

    fn contains_direct(&self, name: &CStr) -> bool {
        if let Some(index) = &self.index {
            return index.contains_key(name);
        }
        self.items.iter().any(|p| {
            record_linear_scan_step();
            p.borrow().name.as_ref() == name
        })
    }

    fn unlink_at(&mut self, idx: usize) -> PropRc {
        let prop = if idx == 0 {
            self.front_removed = self.front_removed.saturating_add(1);
            self.items.pop_front().expect("index 0 exists")
        } else {
            self.items.remove(idx).expect("index exists")
        };
        if self.items.is_empty() {
            self.front_removed = 0;
        }
        if matches!(prop.borrow().data, Data::Group { .. })
            && let Some(gi) = self.groups.iter().position(|(gp, _)| Rc::ptr_eq(gp, &prop))
        {
            self.groups.remove(gi);
        }
        prop
    }

    fn remove_direct(&mut self, name: &CStr) -> Option<PropRc> {
        if let Some(index) = &mut self.index {
            let prop = index.remove(name)?;
            let hint = prop.borrow().pos;
            let idx = if let Some(i) = hint.checked_sub(self.front_removed)
                && self.items.get(i).is_some_and(|p| Rc::ptr_eq(p, &prop))
            {
                i
            } else {
                self.items.iter().position(|p| {
                    record_linear_scan_step();
                    Rc::ptr_eq(p, &prop)
                })?
            };
            return Some(self.unlink_at(idx));
        }
        let idx = self.items.iter().position(|p| {
            record_linear_scan_step();
            p.borrow().name.as_ref() == name
        })?;
        Some(self.unlink_at(idx))
    }
}

#[derive(Debug)]
pub struct Prop {
    pub name: Rc<CStr>,
    pub desc: Option<CString>,
    pub long_desc: Option<CString>,
    pub priv_: usize,
    pub kind: i32,
    pub visible: bool,
    pub enabled: bool,
    /// Cached logical index (`front_removed + deque_idx`) in `parent.items`
    /// for O(1) `next()` traversal; falls back to a linear scan and self-heals
    /// if an earlier non-front sibling was removed.
    pub pos: usize,
    pub parent: Weak<RefCell<Props>>,
    pub modified: Option<ModifiedFn>,
    pub modified2: Option<Modified2Fn>,
    pub data: Data,
}

/// `bstrdup`: NULL stays NULL, anything else (also "") is copied.
pub fn dup(s: Option<&CStr>) -> Option<CString> {
    s.map(CStr::to_owned)
}

/// `s && *s ? bstrdup(s) : NULL`.
pub fn dup_nonempty(s: Option<&CStr>) -> Option<CString> {
    s.filter(|s| !s.is_empty()).map(CStr::to_owned)
}

/* ------------------------------------------------------------------------- */
/* sets */

pub fn create() -> PropsRc {
    Rc::new(RefCell::new(Props {
        param: 0,
        destroy: None,
        flags: 0,
        items: VecDeque::new(),
        front_removed: 0,
        index: None,
        groups: Vec::new(),
        parent: Weak::new(),
    }))
}

/// `obs_properties_set_param`: returns the old param to destroy, if C would.
pub fn set_param(
    props: &PropsRc,
    param: usize,
    destroy: Option<DestroyFn>,
) -> Option<PendingDestroy> {
    let mut p = props.borrow_mut();
    let old = match (p.param, p.destroy) {
        (old, Some(f)) if old != 0 => Some((old, f)),
        _ => None,
    };
    p.param = param;
    p.destroy = destroy;
    old
}

/// `obs_properties_destroy`, minus the free: this set's own param first,
/// then each property taken off the set in order, a group's content
/// destroyed while the group is still held. No borrow is held while `run`
/// calls back, so a callback may change the tree as it can in C: what it
/// removes is not destroyed again, and what it adds is destroyed in turn
/// (#1943).
pub fn destroy(props: &PropsRc, run: &mut dyn FnMut(PendingDestroy)) {
    let own = {
        let p = props.borrow();
        match (p.destroy, p.param) {
            (Some(f), param) if param != 0 => Some((param, f)),
            _ => None,
        }
    };
    if let Some(d) = own {
        run(d);
    }
    loop {
        let next_group = {
            let mut p = props.borrow_mut();
            if p.groups.is_empty() {
                // No item is a `Data::Group`, so `destroy_prop` is a no-op with
                // no callbacks; clear in O(N) in one shot.
                p.items.clear();
                p.index = None;
                p.front_removed = 0;
                break;
            }
            let mut found = None;
            while let Some(item) = p.items.pop_front() {
                p.front_removed = p.front_removed.saturating_add(1);
                if let Some(index) = &mut p.index {
                    index.remove(item.borrow().name.as_ref());
                }
                if matches!(item.borrow().data, Data::Group { .. }) {
                    if let Some(gi) = p.groups.iter().position(|(gp, _)| Rc::ptr_eq(gp, &item)) {
                        p.groups.remove(gi);
                    }
                    found = Some(item);
                    break;
                }
            }
            if p.items.is_empty() {
                p.index = None;
                p.groups.clear();
                p.front_removed = 0;
            }
            found
        };
        match next_group {
            Some(group) => destroy_prop(&group, run),
            None => break,
        }
    }
}

/// `obs_property_destroy`: a group destroys its content. The caller holds
/// `item`, so the content stays alive through its callbacks.
fn destroy_prop(item: &PropRc, run: &mut dyn FnMut(PendingDestroy)) {
    let content = match &item.borrow().data {
        Data::Group { content, .. } => Some(Rc::clone(content)),
        _ => None,
    };
    if let Some(content) = content {
        destroy(&content, run);
    }
}

pub fn first(props: &PropsRc) -> Option<PropRc> {
    props.borrow().items.front().cloned()
}

/// `obs_property_next`: the following property of the same set.
pub fn next(prop: &PropRc) -> Option<PropRc> {
    let (parent, hint) = {
        let b = prop.borrow();
        (b.parent.upgrade()?, b.pos)
    };
    let set = parent.borrow();
    let i = if let Some(idx) = hint.checked_sub(set.front_removed)
        && set.items.get(idx).is_some_and(|p| Rc::ptr_eq(p, prop))
    {
        idx
    } else {
        let idx = set.items.iter().position(|p| Rc::ptr_eq(p, prop))?;
        prop.borrow_mut().pos = set.front_removed.saturating_add(idx);
        idx
    };
    set.items.get(i + 1).cloned()
}

enum GroupTargets {
    Empty,
    One(PropsRc),
    Many(Vec<PropsRc>),
}

fn group_targets(props: &PropsRc) -> GroupTargets {
    let set = props.borrow();
    match set.groups.as_slice() {
        [] => GroupTargets::Empty,
        [(_, only)] => GroupTargets::One(Rc::clone(only)),
        many => {
            record_temp_vec_clone();
            GroupTargets::Many(many.iter().map(|(_, c)| Rc::clone(c)).collect())
        }
    }
}

/// `obs_properties_get`: this set first, then every group, recursively.
pub fn get(props: &PropsRc, name: &CStr) -> Option<PropRc> {
    let set = props.borrow();
    if let Some(p) = set.get_direct(name) {
        return Some(p);
    }
    for (_, content) in &set.groups {
        if let Some(found) = get(content, name) {
            return Some(found);
        }
    }
    None
}

/// `obs_properties_get_parent`: the set holding the group this set is the
/// content of.
pub fn parent(props: &PropsRc) -> Option<PropsRc> {
    let group = props.borrow().parent.upgrade()?;
    group.borrow().parent.upgrade()
}

/// `get_topmost_parent`.
pub fn topmost(props: &PropsRc) -> PropsRc {
    let mut cur = props.clone();
    while let Some(up) = parent(&cur) {
        cur = up;
    }
    cur
}

/// `contains_prop`.
fn contains(props: &PropsRc, name: &CStr) -> bool {
    let set = props.borrow();
    if set.contains_direct(name) {
        return true;
    }
    set.groups
        .iter()
        .any(|(_, content)| contains(content, name))
}

/// `has_prop`: the name is in use anywhere in the tree this set belongs to.
/// C logs `Property '%s' exists` when it is; the C ABI layer does that.
pub fn has_prop(props: &PropsRc, name: &CStr) -> bool {
    contains(&topmost(props), name)
}

/// `obs_properties_remove_by_name`: removes the property from this set, or
/// else from every group, recursively, and destroys it like C: unlinked
/// first, and alive until its callbacks return (#1943).
pub fn remove_by_name(props: &PropsRc, name: &CStr, run: &mut dyn FnMut(PendingDestroy)) {
    let removed = {
        let mut set = props.borrow_mut();
        set.remove_direct(name)
    };
    if let Some(p) = removed {
        destroy_prop(&p, run);
        return;
    }
    match group_targets(props) {
        GroupTargets::Empty => {}
        GroupTargets::One(g) => remove_by_name(&g, name, run),
        GroupTargets::Many(groups) => {
            for g in groups {
                remove_by_name(&g, name, run);
            }
        }
    }
}

/// The properties `obs_properties_apply_settings` calls back, in call
/// order: collected with each group's content before the group itself,
/// then called in reverse.
pub fn apply_settings_order(props: &PropsRc) -> Vec<PropRc> {
    let mut found = Vec::new();
    collect_with_callback(props, &mut found);
    found.reverse();
    found
}

fn collect_with_callback(props: &PropsRc, out: &mut Vec<PropRc>) {
    let set = props.borrow();
    for p in &set.items {
        let b = p.borrow();
        if let Data::Group { content, .. } = &b.data {
            collect_with_callback(content, out);
        }
        if b.modified.is_some() || b.modified2.is_some() {
            out.push(Rc::clone(p));
        }
    }
}

/* ------------------------------------------------------------------------- */
/* adding */

/// Why an `obs_properties_add_*` call returned NULL.
#[derive(Debug, PartialEq, Eq)]
pub enum AddError {
    /// The name is in use in the tree (C logs `Property '%s' exists`).
    Exists,
    /// An editable combo with a non-string format (C logs it).
    EditableNotString,
    /// A NULL, self, recursive or clashing group (C does not log).
    BadGroup,
}

/// `new_prop` after the `has_prop` check.
pub fn add(
    props: &PropsRc,
    name: &CStr,
    desc: Option<&CStr>,
    kind: i32,
    data: Data,
) -> Result<PropRc, AddError> {
    if has_prop(props, name) {
        return Err(AddError::Exists);
    }
    Ok(push(props, name, desc, kind, data))
}

fn push(props: &PropsRc, name: &CStr, desc: Option<&CStr>, kind: i32, data: Data) -> PropRc {
    let group_content = match &data {
        Data::Group { content, .. } => Some(Rc::clone(content)),
        _ => None,
    };
    let mut set = props.borrow_mut();
    let pos = set.front_removed.saturating_add(set.items.len());
    let shared_name: Rc<CStr> = Rc::from(name);
    let p = Rc::new(RefCell::new(Prop {
        name: Rc::clone(&shared_name),
        desc: dup(desc),
        long_desc: None,
        priv_: 0,
        kind,
        visible: true,
        enabled: true,
        pos,
        parent: Rc::downgrade(props),
        modified: None,
        modified2: None,
        data,
    }));
    if let Some(content) = group_content {
        set.groups.push((Rc::clone(&p), content));
    }
    if let Some(index) = &mut set.index {
        index.insert(shared_name, Rc::clone(&p));
    } else if set.items.len() >= INDEX_THRESHOLD {
        let mut index = HashMap::with_capacity_and_hasher(
            (set.items.len() + 1).next_power_of_two(),
            FastBuildHasher::new(),
        );
        for item in &set.items {
            index.insert(Rc::clone(&item.borrow().name), Rc::clone(item));
        }
        index.insert(shared_name, Rc::clone(&p));
        set.index = Some(index);
    }
    set.items.push_back(Rc::clone(&p));
    p
}

pub fn number<T: Default>(min: T, max: T, step: T, kind: i32) -> Number<T> {
    Number {
        min,
        max,
        step,
        kind,
        suffix: None,
    }
}

pub fn add_list(
    props: &PropsRc,
    name: &CStr,
    desc: Option<&CStr>,
    kind: i32,
    format: i32,
) -> Result<PropRc, AddError> {
    if has_prop(props, name) {
        return Err(AddError::Exists);
    }
    if kind == COMBO_TYPE_EDITABLE && format != COMBO_FORMAT_STRING {
        return Err(AddError::EditableNotString);
    }
    Ok(push(
        props,
        name,
        desc,
        ty::LIST,
        Data::List {
            items: Vec::new(),
            kind,
            format,
        },
    ))
}

/// `check_property_group_recursion`.
fn group_recursion(parent: &PropsRc, group: &PropsRc) -> bool {
    group
        .borrow()
        .groups
        .iter()
        .any(|(_, c)| Rc::ptr_eq(c, parent) || Rc::ptr_eq(c, group) || group_recursion(parent, c))
}

/// `obs_properties_add_group`. `has_prop` runs for the name, then (C order)
/// for each content name while checking for duplicates; each hit is
/// reported through `on_exists` so the caller can log it.
pub fn add_group(
    props: &PropsRc,
    name: &CStr,
    desc: Option<&CStr>,
    kind: i32,
    group: Option<&PropsRc>,
    mut on_exists: impl FnMut(&CStr),
) -> Result<PropRc, AddError> {
    let top = topmost(props);
    if contains(&top, name) {
        on_exists(name);
        return Err(AddError::Exists);
    }
    let group = group.ok_or(AddError::BadGroup)?;
    if Rc::ptr_eq(props, group) || group_recursion(props, group) {
        return Err(AddError::BadGroup);
    }
    let conflict = {
        let g = group.borrow();
        g.items.iter().find_map(|p| {
            let prop_name = &p.borrow().name;
            contains(&top, prop_name).then(|| Rc::clone(prop_name))
        })
    };
    if let Some(conflict) = conflict {
        on_exists(&conflict);
        return Err(AddError::BadGroup);
    }
    let p = push(
        props,
        name,
        desc,
        ty::GROUP,
        Data::Group {
            kind,
            content: group.clone(),
        },
    );
    group.borrow_mut().parent = Rc::downgrade(&p);
    Ok(p)
}

/* ------------------------------------------------------------------------- */
/* properties */

/// The set the property belongs to, for `get_topmost_parent(p->parent)`.
pub fn owner(prop: &PropRc) -> Option<PropsRc> {
    prop.borrow().parent.upgrade()
}

pub fn list_add(prop: &PropRc, format: i32, name: Option<&CStr>, value: Value) -> Option<usize> {
    let mut p = prop.borrow_mut();
    match &mut p.data {
        Data::List {
            items, format: f, ..
        } if *f == format => {
            items.push(ListItem {
                name: dup(name),
                disabled: false,
                value,
            });
            Some(items.len() - 1)
        }
        _ => None,
    }
}

/// `da_insert` asserts `idx <= num`; an index past the end is ignored here.
pub fn list_insert(prop: &PropRc, idx: usize, format: i32, name: Option<&CStr>, value: Value) {
    let mut p = prop.borrow_mut();
    if let Data::List {
        items, format: f, ..
    } = &mut p.data
        && *f == format
        && idx <= items.len()
    {
        items.insert(
            idx,
            ListItem {
                name: dup(name),
                disabled: false,
                value,
            },
        );
    }
}

/// `da_insert_new` asserts `idx <= num`; an index past the end is ignored.
pub fn frame_rate_insert<T>(list: &mut Vec<T>, idx: usize, value: T) {
    if idx <= list.len() {
        list.insert(idx, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_self_heals_pos_hint_after_remove_and_flat_destroy() {
        let props = create();
        let p0 = add(&props, c"a", None, ty::BOOL, Data::None).unwrap();
        let p1 = add(&props, c"b", None, ty::BOOL, Data::None).unwrap();
        let p2 = add(&props, c"c", None, ty::BOOL, Data::None).unwrap();
        assert!(props.borrow().groups.is_empty());
        assert!(Rc::ptr_eq(&next(&p0).unwrap(), &p1));
        assert!(Rc::ptr_eq(&next(&p1).unwrap(), &p2));
        assert!(next(&p2).is_none());

        remove_by_name(&props, c"a", &mut |_| {});
        // Removing from the front advances `front_removed`, so `p1`'s `pos == 1`
        // resolves to deque index 0 in O(1) without scanning.
        assert!(Rc::ptr_eq(&next(&p1).unwrap(), &p2));
        assert_eq!(p1.borrow().pos, 1);
        assert!(next(&p2).is_none());

        destroy(&props, &mut |_| {});
        assert!(props.borrow().items.is_empty());
    }
}
