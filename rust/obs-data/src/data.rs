//! Safe core of `libobs/obs-data.c`.
//!
//! User, default, and autoselect values share one item. A user getter reads
//! the user value when one is set, otherwise the default, otherwise the
//! autoselect. Default and autoselect getters read only their own slot.
//! JSON without defaults skips an item that has no user value. The
//! with-defaults dump emits whatever the user getter reads.
//!
//! A user value left behind when `set_autoselect` changes the item type is
//! not reinterpreted. Getters for the new type return the empty value.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::hash::{BuildHasherDefault, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};

use crate::ffi::json;

/// The `RefCell`-style accessors on the per-object lock (#1451).
///
/// libobs shares `obs_data_t`, its items and arrays between threads and
/// makes only the reference count atomic. Each object here is an
/// `Arc<RwLock<_>>`: readers on several threads at once, one writer.
/// Locks are taken in one order, an object before its items, and are never
/// held across a callback or a call into another object's lock of the same
/// kind. A poisoned lock still holds consistent data, because no step here
/// panics with the data half-changed.
trait Lock<T> {
    fn borrow(&self) -> RwLockReadGuard<'_, T>;
    fn borrow_mut(&self) -> RwLockWriteGuard<'_, T>;
}

impl<T> Lock<T> for RwLock<T> {
    fn borrow(&self) -> RwLockReadGuard<'_, T> {
        self.read().unwrap_or_else(|e| e.into_inner())
    }

    fn borrow_mut(&self) -> RwLockWriteGuard<'_, T> {
        self.write().unwrap_or_else(|e| e.into_inner())
    }
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Null = 0,
    String = 1,
    Number = 2,
    Boolean = 3,
    Object = 4,
    Array = 5,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumType {
    Invalid = 0,
    Int = 1,
    Double = 2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fps {
    pub numerator: u32,
    pub denominator: u32,
}

/// Result of a frames-per-second read.
///
/// `fps` is `None` when the call does not write the fraction: the value is
/// missing, or the object stores an option string. `option` is set only on
/// that option path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FpsRead {
    pub ok: bool,
    pub fps: Option<Fps>,
    pub option: Option<String>,
}

#[derive(Clone, Copy)]
enum Slot {
    User,
    Default,
    Autoselect,
}

/// An item's default value, read off the item rather than through its name,
/// so `Data::defaults_from` copies the object in one pass (#1453).
enum DefaultValue {
    Text(Text),
    Int(i64),
    Double(f64),
    Bool(bool),
    Object(Option<Data>),
    Array(Vec<Data>),
}

#[derive(Clone)]
enum Value {
    String(Text),
    Int(i64),
    Double(f64),
    Bool(bool),
    Object(Option<Data>),
    Array(Option<Array>),
}

impl Value {
    fn ty(&self) -> Type {
        match self {
            Value::String(_) => Type::String,
            Value::Int(_) | Value::Double(_) => Type::Number,
            Value::Bool(_) => Type::Boolean,
            Value::Object(_) => Type::Object,
            Value::Array(_) => Type::Array,
        }
    }

    fn string(val: Option<&str>) -> Self {
        Value::String(Text::new(val.unwrap_or("")))
    }
}

fn read_int(value: &Value) -> i64 {
    match value {
        Value::Int(v) => *v,
        Value::Double(v) => *v as i64,
        _ => 0,
    }
}

fn read_double(value: &Value) -> f64 {
    match value {
        Value::Double(v) => *v,
        Value::Int(v) => *v as f64,
        _ => 0.0,
    }
}

fn read_bool(value: &Value) -> bool {
    match value {
        Value::Bool(v) => *v,
        _ => false,
    }
}

/// A string value, stored once with a trailing NUL so the C getters read it
/// in place instead of from a second copy (#1453). It is shared by `Arc`, so
/// a value copied from another object (the defaults copy) refcounts instead
/// of copying the bytes (#1453).
#[derive(Clone)]
pub(crate) struct Text {
    nul_terminated: Arc<str>,
    /// False for an empty string or one with an interior NUL: C then reads
    /// "", as it did from the old `CString` copy.
    c_readable: bool,
}

impl Text {
    fn new(text: &str) -> Self {
        let mut buf = String::with_capacity(text.len() + 1);
        buf.push_str(text);
        buf.push('\0');
        Self {
            nul_terminated: Arc::from(buf),
            c_readable: !text.is_empty() && !text.contains('\0'),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.nul_terminated[..self.nul_terminated.len() - 1]
    }

    fn c_ptr(&self) -> *const std::ffi::c_char {
        if self.c_readable {
            self.nul_terminated.as_ptr().cast()
        } else {
            c"".as_ptr()
        }
    }
}

fn c_ptr(value: Option<&Value>) -> *const std::ffi::c_char {
    match value {
        Some(Value::String(text)) => text.c_ptr(),
        _ => c"".as_ptr(),
    }
}

/// Names up to this many bytes are stored in the item's own allocation,
/// as C stores the name in the item block (#1453).
const NAME_INLINE: usize = 31;

/// The hash of a name's bytes, the same for every object in the process.
fn name_hash(bytes: &[u8]) -> u64 {
    #[cfg(debug_assertions)]
    NAME_HASHES.with(|n| n.set(n.get() + 1));
    static STATE: OnceLock<foldhash::fast::RandomState> = OnceLock::new();
    std::hash::BuildHasher::hash_one(STATE.get_or_init(Default::default), bytes)
}

/// How many name hashes this thread computed. Counted in debug builds
/// only, so tests can check a lookup hashes its name once (#6576).
#[doc(hidden)]
pub fn name_hash_count() -> u64 {
    #[cfg(debug_assertions)]
    return NAME_HASHES.with(std::cell::Cell::get);
    #[cfg(not(debug_assertions))]
    0
}

/// How many target write locks `set_slot`/`apply` acquired on this thread.
/// Counted in debug builds only, so tests can verify `Data::apply` batches
/// its target write lock (#6576).
#[doc(hidden)]
pub fn data_write_lock_count() -> u64 {
    #[cfg(debug_assertions)]
    return DATA_WRITE_LOCKS.with(std::cell::Cell::get);
    #[cfg(not(debug_assertions))]
    0
}

/// How many `Item` handles `Data::item` cloned on this thread. Counted in
/// debug builds only, so tests can verify `has_*`/`get_*`/`unset_*` read
/// items without cloning `Arc<ItemNode>` (#6576).
#[doc(hidden)]
pub fn item_handle_count() -> u64 {
    #[cfg(debug_assertions)]
    return ITEM_HANDLES.with(std::cell::Cell::get);
    #[cfg(not(debug_assertions))]
    0
}

#[cfg(debug_assertions)]
thread_local! {
    static NAME_HASHES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static DATA_WRITE_LOCKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static ITEM_HANDLES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// An item name: its bytes, a NUL after them, and their hash. A name with
/// a NUL inside is stored empty, as before.
#[derive(Clone)]
struct Name {
    hash: u64,
    text: NameText,
}

#[derive(Clone)]
enum NameText {
    Inline { len: u8, buf: [u8; NAME_INLINE + 1] },
    Heap(Box<CStr>),
}

/// The bytes a name is stored and looked up by: a name with a NUL inside is
/// stored as the empty name, which is what C's `strcpy` leaves in the item
/// (#1453). Lookup and storage share it so a new item hashes the name once.
fn name_bytes(name: &str) -> &[u8] {
    let bytes = name.as_bytes();
    if bytes.contains(&0) { &[] } else { bytes }
}

impl Name {
    /// A name from bytes the caller already normalized and hashed, so a set
    /// that hashed the name for its lookup does not hash it a second time to
    /// store it (#1453).
    fn with_hash(bytes: &[u8], hash: u64) -> Self {
        let text = if bytes.len() <= NAME_INLINE {
            let mut buf = [0u8; NAME_INLINE + 1];
            buf[..bytes.len()].copy_from_slice(bytes);
            NameText::Inline {
                len: bytes.len() as u8,
                buf,
            }
        } else {
            NameText::Heap(CString::new(bytes).unwrap_or_default().into_boxed_c_str())
        };
        Self { hash, text }
    }

    fn bytes(&self) -> &[u8] {
        match &self.text {
            NameText::Inline { len, buf } => &buf[..*len as usize],
            NameText::Heap(text) => text.to_bytes(),
        }
    }

    fn is(&self, hash: u64, bytes: &[u8]) -> bool {
        self.hash == hash && self.bytes() == bytes
    }

    fn as_c_str(&self) -> &CStr {
        match &self.text {
            // `buf` is zero after `len` bytes that hold no NUL.
            NameText::Inline { len, buf } => {
                CStr::from_bytes_with_nul(&buf[..=*len as usize]).unwrap_or(c"")
            }
            NameText::Heap(text) => text,
        }
    }

    fn string(&self) -> String {
        String::from_utf8_lossy(self.bytes()).into_owned()
    }
}

/// An item and its name. The name never changes, so it is outside the
/// lock: a lookup reads it without locking the item (#1450). One
/// allocation per item (#1453).
pub(crate) struct ItemNode {
    name: Name,
    lock: RwLock<ItemInner>,
    /// A hint at this item's index in its parent's `items`, so
    /// `obs_data_item_next` finds the current item without scanning from
    /// the start. Items are only appended or removed, so the real index is
    /// never above the hint. It is always checked with `Arc::ptr_eq`, so a
    /// stale hint costs time, never correctness.
    pos: AtomicUsize,
}

impl ItemNode {
    fn new(name: Name, inner: ItemInner) -> Self {
        Self {
            name,
            lock: RwLock::new(inner),
            pos: AtomicUsize::new(0),
        }
    }

    fn new_with_hash(bytes: &[u8], hash: u64, inner: ItemInner) -> Self {
        Self::new(Name::with_hash(bytes, hash), inner)
    }
}

impl std::ops::Deref for ItemNode {
    type Target = RwLock<ItemInner>;

    fn deref(&self) -> &Self::Target {
        &self.lock
    }
}

pub(crate) struct ItemInner {
    ty: Type,
    user: Option<Value>,
    default: Option<Value>,
    autoselect: Option<Value>,
    parent: Option<Weak<RwLock<DataInner>>>,
}

impl ItemInner {
    fn create(slot: Slot, value: Value, parent: Weak<RwLock<DataInner>>) -> Self {
        let mut item = Self {
            ty: value.ty(),
            user: None,
            default: None,
            autoselect: None,
            parent: Some(parent),
        };
        item.write(slot, value);
        item
    }

    fn write(&mut self, slot: Slot, value: Value) {
        match slot {
            Slot::Default => {
                if self.ty != value.ty() {
                    return;
                }
                self.ty = value.ty();
                self.default = Some(value);
            }
            Slot::Autoselect => {
                self.ty = value.ty();
                self.autoselect = Some(value);
            }
            Slot::User => {
                self.ty = value.ty();
                self.user = Some(value);
            }
        }
    }

    fn front(&self) -> Option<&Value> {
        self.user
            .as_ref()
            .or(self.default.as_ref())
            .or(self.autoselect.as_ref())
    }

    fn front_c(&self) -> *const std::ffi::c_char {
        c_ptr(self.front())
    }

    fn user_string(&self) -> String {
        if self.ty != Type::String {
            return String::new();
        }
        match self.front() {
            Some(Value::String(text)) => text.as_str().to_owned(),
            _ => String::new(),
        }
    }

    fn user_int(&self) -> i64 {
        if self.ty != Type::Number {
            return 0;
        }
        self.front().map(read_int).unwrap_or(0)
    }

    fn user_double(&self) -> f64 {
        if self.ty != Type::Number {
            return 0.0;
        }
        self.front().map(read_double).unwrap_or(0.0)
    }

    fn user_bool(&self) -> bool {
        if self.ty != Type::Boolean {
            return false;
        }
        self.front().map(read_bool).unwrap_or(false)
    }

    fn user_obj(&self) -> Option<Data> {
        if self.ty != Type::Object {
            return None;
        }
        match self.front() {
            Some(Value::Object(obj)) => obj.clone(),
            _ => None,
        }
    }

    fn user_array(&self) -> Option<Array> {
        if self.ty != Type::Array {
            return None;
        }
        match self.front() {
            Some(Value::Array(array)) => array.clone(),
            _ => None,
        }
    }

    fn user_numtype(&self) -> NumType {
        if self.ty != Type::Number {
            return NumType::Invalid;
        }
        match self.front() {
            Some(Value::Int(_)) => NumType::Int,
            Some(Value::Double(_)) => NumType::Double,
            _ => NumType::Invalid,
        }
    }

    fn slot_string(&self, slot: Slot) -> String {
        if self.ty != Type::String {
            return String::new();
        }
        let value = match slot {
            Slot::User => &self.user,
            Slot::Default => &self.default,
            Slot::Autoselect => &self.autoselect,
        };
        match value {
            Some(Value::String(text)) => text.as_str().to_owned(),
            _ => String::new(),
        }
    }

    fn slot_int(&self, slot: Slot) -> i64 {
        if self.ty != Type::Number {
            return 0;
        }
        let value = match slot {
            Slot::User => &self.user,
            Slot::Default => &self.default,
            Slot::Autoselect => &self.autoselect,
        };
        value.as_ref().map(read_int).unwrap_or(0)
    }

    fn slot_double(&self, slot: Slot) -> f64 {
        if self.ty != Type::Number {
            return 0.0;
        }
        let value = match slot {
            Slot::User => &self.user,
            Slot::Default => &self.default,
            Slot::Autoselect => &self.autoselect,
        };
        value.as_ref().map(read_double).unwrap_or(0.0)
    }

    fn slot_bool(&self, slot: Slot) -> bool {
        if self.ty != Type::Boolean {
            return false;
        }
        let value = match slot {
            Slot::User => &self.user,
            Slot::Default => &self.default,
            Slot::Autoselect => &self.autoselect,
        };
        value.as_ref().map(read_bool).unwrap_or(false)
    }

    fn slot_obj(&self, slot: Slot) -> Option<Data> {
        if self.ty != Type::Object {
            return None;
        }
        let value = match slot {
            Slot::User => &self.user,
            Slot::Default => &self.default,
            Slot::Autoselect => &self.autoselect,
        };
        match value {
            Some(Value::Object(obj)) => obj.clone(),
            _ => None,
        }
    }

    fn slot_array(&self, slot: Slot) -> Option<Array> {
        if self.ty != Type::Array {
            return None;
        }
        let value = match slot {
            Slot::User => &self.user,
            Slot::Default => &self.default,
            Slot::Autoselect => &self.autoselect,
        };
        match value {
            Some(Value::Array(array)) => array.clone(),
            _ => None,
        }
    }

    /// The value `obs_data_get_defaults` stores for this item: its default
    /// slot, numbered the way `numtype` reads the front value. A `Null` item
    /// has none. Copying it out by item, not by name, is what lets
    /// `Data::defaults_from` build the fresh object without a lookup per
    /// item (#1453).
    fn defaults_value(&self) -> Option<DefaultValue> {
        match self.ty {
            Type::Null => None,
            Type::String => Some(DefaultValue::Text(match &self.default {
                Some(Value::String(text)) => text.clone(),
                _ => Text::new(""),
            })),
            Type::Number => match self.front() {
                Some(Value::Int(_)) => Some(DefaultValue::Int(self.slot_int(Slot::Default))),
                Some(Value::Double(_)) => {
                    Some(DefaultValue::Double(self.slot_double(Slot::Default)))
                }
                _ => None,
            },
            Type::Boolean => Some(DefaultValue::Bool(self.slot_bool(Slot::Default))),
            Type::Object => Some(DefaultValue::Object(self.slot_obj(Slot::Default))),
            Type::Array => Some(DefaultValue::Array(
                self.slot_array(Slot::Default)
                    .map(|array| array.elements())
                    .unwrap_or_default(),
            )),
        }
    }

    fn slot_string_ptr(&self, slot: Slot) -> *const std::ffi::c_char {
        if self.ty != Type::String {
            return c"".as_ptr();
        }
        // User getters fall through. Default and autoselect do not.
        if matches!(slot, Slot::User) {
            return self.front_c();
        }
        c_ptr(match slot {
            Slot::User => self.user.as_ref(),
            Slot::Default => self.default.as_ref(),
            Slot::Autoselect => self.autoselect.as_ref(),
        })
    }
}

/// One setting. The pointer stays stable for the life of the item.
#[derive(Clone)]
pub struct Item {
    pub(crate) inner: Arc<ItemNode>,
}

impl Item {
    fn from_rc(inner: Arc<ItemNode>) -> Self {
        Self { inner }
    }

    pub fn name(&self) -> String {
        self.inner.name.string()
    }

    pub fn ty(&self) -> Type {
        self.inner.borrow().ty
    }

    pub fn numtype(&self) -> NumType {
        self.inner.borrow().user_numtype()
    }

    pub fn has_user_value(&self) -> bool {
        self.inner.borrow().user.is_some()
    }

    pub fn has_default_value(&self) -> bool {
        self.inner.borrow().default.is_some()
    }

    pub fn has_autoselect_value(&self) -> bool {
        self.inner.borrow().autoselect.is_some()
    }

    pub fn get_string(&self) -> String {
        self.inner.borrow().user_string()
    }

    pub fn get_int(&self) -> i64 {
        self.inner.borrow().user_int()
    }

    pub fn get_double(&self) -> f64 {
        self.inner.borrow().user_double()
    }

    pub fn get_bool(&self) -> bool {
        self.inner.borrow().user_bool()
    }

    pub fn get_obj(&self) -> Option<Data> {
        self.inner.borrow().user_obj()
    }

    pub fn get_array(&self) -> Option<Array> {
        self.inner.borrow().user_array()
    }

    pub fn get_autoselect_int(&self) -> i64 {
        self.inner.borrow().slot_int(Slot::Autoselect)
    }

    pub fn get_default_string(&self) -> String {
        self.inner.borrow().slot_string(Slot::Default)
    }

    pub fn get_default_int(&self) -> i64 {
        self.inner.borrow().slot_int(Slot::Default)
    }

    pub fn get_default_double(&self) -> f64 {
        self.inner.borrow().slot_double(Slot::Default)
    }

    pub fn get_default_bool(&self) -> bool {
        self.inner.borrow().slot_bool(Slot::Default)
    }

    pub fn get_default_obj(&self) -> Option<Data> {
        self.inner.borrow().slot_obj(Slot::Default)
    }

    pub fn get_default_array(&self) -> Option<Array> {
        self.inner.borrow().slot_array(Slot::Default)
    }

    pub fn get_autoselect_string(&self) -> String {
        self.inner.borrow().slot_string(Slot::Autoselect)
    }

    pub fn get_autoselect_double(&self) -> f64 {
        self.inner.borrow().slot_double(Slot::Autoselect)
    }

    pub fn get_autoselect_bool(&self) -> bool {
        self.inner.borrow().slot_bool(Slot::Autoselect)
    }

    pub fn get_autoselect_obj(&self) -> Option<Data> {
        self.inner.borrow().slot_obj(Slot::Autoselect)
    }

    pub fn get_autoselect_array(&self) -> Option<Array> {
        self.inner.borrow().slot_array(Slot::Autoselect)
    }

    pub fn set_string(&self, val: Option<&str>) {
        self.write(Slot::User, Value::string(val));
    }

    pub fn set_int(&self, val: i64) {
        self.write(Slot::User, Value::Int(val));
    }

    pub fn set_double(&self, val: f64) {
        self.write(Slot::User, Value::Double(val));
    }

    pub fn set_bool(&self, val: bool) {
        self.write(Slot::User, Value::Bool(val));
    }

    pub fn set_obj(&self, val: Option<&Data>) {
        self.write(Slot::User, Value::Object(val.cloned()));
    }

    pub fn set_array(&self, val: Option<&Array>) {
        self.write(Slot::User, Value::Array(val.cloned()));
    }

    pub fn set_default_string(&self, val: Option<&str>) {
        self.write(Slot::Default, Value::string(val));
    }

    pub fn set_default_int(&self, val: i64) {
        self.write(Slot::Default, Value::Int(val));
    }

    pub fn set_default_double(&self, val: f64) {
        self.write(Slot::Default, Value::Double(val));
    }

    pub fn set_default_bool(&self, val: bool) {
        self.write(Slot::Default, Value::Bool(val));
    }

    pub fn set_default_obj(&self, val: Option<&Data>) {
        self.write(Slot::Default, Value::Object(val.cloned()));
    }

    pub fn set_default_array(&self, val: Option<&Array>) {
        self.write(Slot::Default, Value::Array(val.cloned()));
    }

    pub fn set_autoselect_string(&self, val: Option<&str>) {
        self.write(Slot::Autoselect, Value::string(val));
    }

    pub fn set_autoselect_int(&self, val: i64) {
        self.write(Slot::Autoselect, Value::Int(val));
    }

    pub fn set_autoselect_double(&self, val: f64) {
        self.write(Slot::Autoselect, Value::Double(val));
    }

    pub fn set_autoselect_bool(&self, val: bool) {
        self.write(Slot::Autoselect, Value::Bool(val));
    }

    pub fn set_autoselect_obj(&self, val: Option<&Data>) {
        self.write(Slot::Autoselect, Value::Object(val.cloned()));
    }

    pub fn set_autoselect_array(&self, val: Option<&Array>) {
        self.write(Slot::Autoselect, Value::Array(val.cloned()));
    }

    pub fn unset_user_value(&self) {
        let mut item = self.inner.borrow_mut();
        item.user = None;
    }

    pub fn unset_default_value(&self) {
        let mut item = self.inner.borrow_mut();
        item.default = None;
    }

    pub fn unset_autoselect_value(&self) {
        let mut item = self.inner.borrow_mut();
        item.autoselect = None;
    }

    fn write(&self, slot: Slot, value: Value) {
        self.inner.borrow_mut().write(slot, value);
    }

    /// Releases this handle and returns the next item, if there is one.
    pub fn next(self) -> Option<Item> {
        let next = self.peek_next();
        drop(self);
        next.map(Item::from_rc)
    }

    fn peek_next(&self) -> Option<Arc<ItemNode>> {
        let parent = self.inner.borrow().parent.clone();
        let parent = parent.and_then(|weak| weak.upgrade())?;
        let data = parent.borrow();
        let idx = data.position(&self.inner)?;
        let next = data.items.get(idx + 1)?;
        // The walk's next step then finds `next` on the first compare, even
        // after erases moved it down (C follows `hh.next`, O(1)).
        next.pos.store(idx + 1, Ordering::Relaxed);
        Some(Arc::clone(next))
    }

    /// Drops the object's reference. This handle stays usable.
    pub fn remove(&self) {
        let parent = self.inner.borrow().parent.clone();
        let Some(parent) = parent.and_then(|weak| weak.upgrade()) else {
            return;
        };
        parent.borrow_mut().remove(&self.inner);
        self.inner.borrow_mut().parent = None;
    }

    pub(crate) fn is_attached(&self) -> bool {
        self.inner
            .borrow()
            .parent
            .as_ref()
            .is_some_and(|weak| weak.upgrade().is_some())
    }

    pub(crate) fn name_ptr(&self) -> *const std::ffi::c_char {
        self.inner.name.as_c_str().as_ptr()
    }

    pub(crate) fn string_ptr(&self) -> *const std::ffi::c_char {
        self.inner.borrow().slot_string_ptr(Slot::User)
    }

    pub(crate) fn default_string_ptr(&self) -> *const std::ffi::c_char {
        self.inner.borrow().slot_string_ptr(Slot::Default)
    }

    pub(crate) fn autoselect_string_ptr(&self) -> *const std::ffi::c_char {
        self.inner.borrow().slot_string_ptr(Slot::Autoselect)
    }
}

/// The name index, keyed by the name hash every item already stores, so a
/// lookup hashes its name once (#6576). That hash is foldhash, fast on
/// short settings keys and seeded per process (#1453); the map passes it
/// through instead of hashing it again.
type NameIndex = HashMap<u64, Bucket, BuildHasherDefault<HashPass>>;

/// The items whose names share one hash: nearly always one.
enum Bucket {
    One(Arc<ItemNode>),
    Many(Vec<Arc<ItemNode>>),
}

impl Bucket {
    fn find(&self, bytes: &[u8]) -> Option<&Arc<ItemNode>> {
        match self {
            Bucket::One(item) => (item.name.bytes() == bytes).then_some(item),
            Bucket::Many(items) => items.iter().find(|item| item.name.bytes() == bytes),
        }
    }
}

/// A hasher that returns the `u64` key it is given, already a hash.
#[derive(Default)]
struct HashPass(u64);

impl Hasher for HashPass {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(b);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

fn index_insert(index: &mut NameIndex, item: Arc<ItemNode>) {
    use std::collections::hash_map::Entry;
    match index.entry(item.name.hash) {
        Entry::Vacant(slot) => {
            slot.insert(Bucket::One(item));
        }
        Entry::Occupied(mut slot) => {
            let bucket = slot.get_mut();
            *bucket = match std::mem::replace(bucket, Bucket::Many(Vec::new())) {
                Bucket::One(first) => Bucket::Many(vec![first, item]),
                Bucket::Many(mut items) => {
                    items.push(item);
                    Bucket::Many(items)
                }
            };
        }
    }
}

fn index_remove(index: &mut NameIndex, item: &Arc<ItemNode>) {
    let hash = item.name.hash;
    let Some(bucket) = index.get_mut(&hash) else {
        return;
    };
    match bucket {
        Bucket::One(found) => {
            if Arc::ptr_eq(found, item) {
                index.remove(&hash);
            }
        }
        Bucket::Many(items) => {
            items.retain(|i| !Arc::ptr_eq(i, item));
            match items.len() {
                0 => {
                    index.remove(&hash);
                }
                1 => *bucket = Bucket::One(items.pop().expect("one item")),
                _ => {}
            }
        }
    }
}

/// Up to this many items, a lookup compares the name hashes in order.
/// Settings objects are mostly this small, and for them the index costs
/// more to build than it saves (#1453).
const INDEX_MIN: usize = 16;

pub(crate) struct DataInner {
    /// The items in insertion order, which is the JSON order. Names are
    /// unique: a set of an existing name updates its item.
    items: Vec<Arc<ItemNode>>,
    /// The same items by name once there are more than `INDEX_MIN`, so a
    /// lookup does not walk every item (#1450).
    index: Option<NameIndex>,
    json: Option<CString>,
}

impl DataInner {
    fn find(&self, name: &str) -> Option<&Arc<ItemNode>> {
        let bytes = name_bytes(name);
        self.find_hashed(name_hash(bytes), bytes)
    }

    /// The lookup for a caller that already has the name's normalized bytes
    /// and hash (#1453).
    fn find_hashed(&self, hash: u64, bytes: &[u8]) -> Option<&Arc<ItemNode>> {
        match &self.index {
            Some(index) => index.get(&hash).and_then(|bucket| bucket.find(bytes)),
            None => self.items.iter().find(|item| item.name.is(hash, bytes)),
        }
    }

    /// The index of `item` in `items`. It starts at the item's hint and
    /// walks down, since an item only moves down when an earlier one is
    /// removed; on a hit it is one compare.
    fn position(&self, item: &Arc<ItemNode>) -> Option<usize> {
        let last = self.items.len().checked_sub(1)?;
        let hint = item.pos.load(Ordering::Relaxed).min(last);
        self.items[..=hint]
            .iter()
            .rposition(|i| Arc::ptr_eq(i, item))
    }

    fn push(&mut self, item: Arc<ItemNode>) {
        item.pos.store(self.items.len(), Ordering::Relaxed);
        if let Some(index) = &mut self.index {
            index_insert(index, Arc::clone(&item));
        }
        if self.items.is_empty() {
            // Room for a typical settings object in one allocation (#1453).
            self.items.reserve(INDEX_MIN);
        }
        self.items.push(item);
        if self.index.is_none() && self.items.len() > INDEX_MIN {
            let mut index = NameIndex::with_capacity_and_hasher(
                self.items.len() * 2,
                BuildHasherDefault::default(),
            );
            for item in &self.items {
                index_insert(&mut index, Arc::clone(item));
            }
            self.index = Some(index);
        }
    }

    fn remove(&mut self, item: &Arc<ItemNode>) {
        let Some(at) = self.items.iter().position(|i| Arc::ptr_eq(i, item)) else {
            return;
        };
        let item = self.items.remove(at);
        if let Some(index) = &mut self.index {
            index_remove(index, &item);
        }
    }
}

/// A JSON object of settings. Cloning addrefs; dropping releases.
#[derive(Clone)]
pub struct Data {
    pub(crate) inner: Arc<RwLock<DataInner>>,
}

impl Data {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(DataInner {
                items: Vec::new(),
                index: None,
                json: None,
            })),
        }
    }

    pub fn from_json(text: &str) -> Option<Self> {
        json::load_data(text)
    }

    pub fn from_json_file(path: &Path) -> Option<Self> {
        let text = read_utf8(path)?;
        Self::from_json(&text)
    }

    pub fn from_json_file_safe(path: &Path, backup_ext: &str) -> Option<Self> {
        if let Some(data) = Self::from_json_file(path) {
            return Some(data);
        }
        if backup_ext.is_empty() {
            return None;
        }
        let backup = with_ext(path, backup_ext);
        if !backup.exists() {
            return None;
        }
        let _ = std::fs::remove_file(path);
        std::fs::rename(&backup, path).ok()?;
        Self::from_json_file(path)
    }

    pub fn defaults_from(src: Option<&Data>) -> Data {
        let out = Data::new();
        let Some(src) = src else {
            return out;
        };
        // One read of the source, then one pass over a fresh object: the
        // source's names are unique and copied in order, so neither side
        // needs a name lookup or an intermediate `String` per item (#1453).
        // The string values are copied out under the source's lock and the
        // nested objects are only addref'd, so no source lock is held while
        // `defaults_from` recurses.
        let plan: Vec<(Name, DefaultValue)> = {
            let inner = src.inner.borrow();
            let mut plan = Vec::with_capacity(inner.items.len());
            for node in &inner.items {
                let item = node.borrow();
                if let Some(value) = item.defaults_value() {
                    plan.push((node.name.clone(), value));
                }
            }
            plan
        };
        // Build the output under its own write lock, one item at a time: the
        // values recurse into other objects, never into `out`, so the lock is
        // not held across anything that can take it again.
        let mut inner = out.inner.borrow_mut();
        inner.items.reserve(plan.len());
        let parent = Arc::downgrade(&out.inner);
        for (name, value) in plan {
            let value = match value {
                DefaultValue::Text(text) => Value::String(text),
                DefaultValue::Int(val) => Value::Int(val),
                DefaultValue::Double(val) => Value::Double(val),
                DefaultValue::Bool(val) => Value::Bool(val),
                DefaultValue::Object(child) => {
                    let defaults = Data::defaults_from(child.as_ref());
                    Value::Object(Some(defaults))
                }
                DefaultValue::Array(elements) => {
                    let defaults = Array::new();
                    for element in elements {
                        defaults.push(Some(&Data::defaults_from(Some(&element))));
                    }
                    Value::Array(Some(defaults))
                }
            };
            let item = ItemInner::create(Slot::User, value, parent.clone());
            inner.push(Arc::new(ItemNode::new(name, item)));
        }
        drop(inner);
        out
    }

    pub fn json(&self) -> String {
        self.dump(false, false)
    }

    pub fn json_with_defaults(&self) -> String {
        self.dump(false, true)
    }

    pub fn json_pretty(&self) -> String {
        self.dump(true, false)
    }

    pub fn json_pretty_with_defaults(&self) -> String {
        self.dump(true, true)
    }

    pub fn last_json(&self) -> Option<String> {
        self.inner
            .borrow()
            .json
            .as_ref()
            .map(|text| text.to_string_lossy().into_owned())
    }

    pub fn save_json(&self, path: &Path) -> bool {
        let text = self.json();
        if text.is_empty() {
            return false;
        }
        std::fs::write(path, text.as_bytes()).is_ok()
    }

    pub fn save_json_safe(&self, path: &Path, temp_ext: &str, backup_ext: &str) -> bool {
        self.save_text(path, temp_ext, backup_ext, false)
    }

    pub fn save_json_pretty_safe(&self, path: &Path, temp_ext: &str, backup_ext: &str) -> bool {
        self.save_text(path, temp_ext, backup_ext, true)
    }

    fn save_text(&self, path: &Path, temp_ext: &str, backup_ext: &str, pretty: bool) -> bool {
        if temp_ext.is_empty() {
            return false;
        }
        let text = if pretty {
            self.json_pretty()
        } else {
            self.json()
        };
        if text.is_empty() {
            return false;
        }
        let temp = with_ext(path, temp_ext);
        if std::fs::write(&temp, text.as_bytes()).is_err() {
            return false;
        }
        let backup = if backup_ext.is_empty() {
            None
        } else {
            Some(with_ext(path, backup_ext))
        };
        replace_file(path, &temp, backup.as_deref())
    }

    pub fn set_string(&self, name: &str, val: Option<&str>) {
        self.set_slot(name, Slot::User, Value::string(val));
    }

    pub fn set_int(&self, name: &str, val: i64) {
        self.set_slot(name, Slot::User, Value::Int(val));
    }

    pub fn set_double(&self, name: &str, val: f64) {
        self.set_slot(name, Slot::User, Value::Double(val));
    }

    pub fn set_bool(&self, name: &str, val: bool) {
        self.set_slot(name, Slot::User, Value::Bool(val));
    }

    pub fn set_obj(&self, name: &str, obj: Option<&Data>) {
        self.set_slot(name, Slot::User, Value::Object(obj.cloned()));
    }

    pub fn set_array(&self, name: &str, array: Option<&Array>) {
        self.set_slot(name, Slot::User, Value::Array(array.cloned()));
    }

    pub fn set_default_string(&self, name: &str, val: Option<&str>) {
        self.set_slot(name, Slot::Default, Value::string(val));
    }

    pub fn set_default_int(&self, name: &str, val: i64) {
        self.set_slot(name, Slot::Default, Value::Int(val));
    }

    pub fn set_default_double(&self, name: &str, val: f64) {
        self.set_slot(name, Slot::Default, Value::Double(val));
    }

    pub fn set_default_bool(&self, name: &str, val: bool) {
        self.set_slot(name, Slot::Default, Value::Bool(val));
    }

    pub fn set_default_obj(&self, name: &str, obj: Option<&Data>) {
        self.set_slot(name, Slot::Default, Value::Object(obj.cloned()));
    }

    pub fn set_default_array(&self, name: &str, array: Option<&Array>) {
        self.set_slot(name, Slot::Default, Value::Array(array.cloned()));
    }

    pub fn set_autoselect_string(&self, name: &str, val: Option<&str>) {
        self.set_slot(name, Slot::Autoselect, Value::string(val));
    }

    pub fn set_autoselect_int(&self, name: &str, val: i64) {
        self.set_slot(name, Slot::Autoselect, Value::Int(val));
    }

    pub fn set_autoselect_double(&self, name: &str, val: f64) {
        self.set_slot(name, Slot::Autoselect, Value::Double(val));
    }

    pub fn set_autoselect_bool(&self, name: &str, val: bool) {
        self.set_slot(name, Slot::Autoselect, Value::Bool(val));
    }

    pub fn set_autoselect_obj(&self, name: &str, obj: Option<&Data>) {
        self.set_slot(name, Slot::Autoselect, Value::Object(obj.cloned()));
    }

    pub fn set_autoselect_array(&self, name: &str, array: Option<&Array>) {
        self.set_slot(name, Slot::Autoselect, Value::Array(array.cloned()));
    }

    pub fn get_string(&self, name: &str) -> String {
        self.read_item(name, ItemInner::user_string)
            .unwrap_or_default()
    }

    pub fn get_int(&self, name: &str) -> i64 {
        self.read_item(name, |item| item.user_int()).unwrap_or(0)
    }

    pub fn get_double(&self, name: &str) -> f64 {
        self.read_item(name, |item| item.user_double())
            .unwrap_or(0.0)
    }

    pub fn get_bool(&self, name: &str) -> bool {
        self.read_item(name, |item| item.user_bool())
            .unwrap_or(false)
    }

    pub fn get_obj(&self, name: &str) -> Option<Data> {
        self.read_item(name, ItemInner::user_obj).flatten()
    }

    pub fn get_array(&self, name: &str) -> Option<Array> {
        self.read_item(name, ItemInner::user_array).flatten()
    }

    pub fn get_default_string(&self, name: &str) -> String {
        self.read_item(name, |item| item.slot_string(Slot::Default))
            .unwrap_or_default()
    }

    pub fn get_default_int(&self, name: &str) -> i64 {
        self.read_item(name, |item| item.slot_int(Slot::Default))
            .unwrap_or(0)
    }

    pub fn get_default_double(&self, name: &str) -> f64 {
        self.read_item(name, |item| item.slot_double(Slot::Default))
            .unwrap_or(0.0)
    }

    pub fn get_default_bool(&self, name: &str) -> bool {
        self.read_item(name, |item| item.slot_bool(Slot::Default))
            .unwrap_or(false)
    }

    pub fn get_default_obj(&self, name: &str) -> Option<Data> {
        self.read_item(name, |item| item.slot_obj(Slot::Default))
            .flatten()
    }

    pub fn get_default_array(&self, name: &str) -> Option<Array> {
        self.read_item(name, |item| item.slot_array(Slot::Default))
            .flatten()
    }

    pub fn get_autoselect_string(&self, name: &str) -> String {
        self.read_item(name, |item| item.slot_string(Slot::Autoselect))
            .unwrap_or_default()
    }

    pub fn get_autoselect_int(&self, name: &str) -> i64 {
        self.read_item(name, |item| item.slot_int(Slot::Autoselect))
            .unwrap_or(0)
    }

    pub fn get_autoselect_double(&self, name: &str) -> f64 {
        self.read_item(name, |item| item.slot_double(Slot::Autoselect))
            .unwrap_or(0.0)
    }

    pub fn get_autoselect_bool(&self, name: &str) -> bool {
        self.read_item(name, |item| item.slot_bool(Slot::Autoselect))
            .unwrap_or(false)
    }

    pub fn get_autoselect_obj(&self, name: &str) -> Option<Data> {
        self.read_item(name, |item| item.slot_obj(Slot::Autoselect))
            .flatten()
    }

    pub fn get_autoselect_array(&self, name: &str) -> Option<Array> {
        self.read_item(name, |item| item.slot_array(Slot::Autoselect))
            .flatten()
    }

    pub fn has_user_value(&self, name: &str) -> bool {
        self.read_item(name, |item| item.user.is_some())
            .unwrap_or(false)
    }

    pub fn has_default_value(&self, name: &str) -> bool {
        self.read_item(name, |item| item.default.is_some())
            .unwrap_or(false)
    }

    pub fn has_autoselect_value(&self, name: &str) -> bool {
        self.read_item(name, |item| item.autoselect.is_some())
            .unwrap_or(false)
    }

    pub fn unset_user_value(&self, name: &str) {
        drop(self.write_item(name, |item| item.user.take()));
    }

    pub fn unset_default_value(&self, name: &str) {
        drop(self.write_item(name, |item| item.default.take()));
    }

    pub fn unset_autoselect_value(&self, name: &str) {
        drop(self.write_item(name, |item| item.autoselect.take()));
    }

    pub fn apply(&self, src: &Data) {
        if Arc::ptr_eq(&self.inner, &src.inner) {
            return;
        }
        // Snapshot `(Name, Value)` under `src`'s read lock, keeping each
        // item's inline `Name` and precomputed hash instead of allocating a
        // `String` per item and re-hashing on every `set_slot` (#6576).
        // `src`'s lock is released before recursing into nested objects or
        // acquiring `self`'s write lock.
        let mut copies: Vec<(Name, Value)> = {
            let src_inner = src.inner.borrow();
            let mut out = Vec::with_capacity(src_inner.items.len());
            for node in &src_inner.items {
                let item = node.borrow();
                let Some(user) = item.user.as_ref() else {
                    continue;
                };
                if matches!(user, Value::Object(None) | Value::Array(None)) {
                    continue;
                }
                out.push((node.name.clone(), user.clone()));
            }
            out
        };
        if copies.is_empty() {
            return;
        }
        for (_, value) in &mut copies {
            match value {
                Value::Object(Some(obj)) => {
                    let copy = Data::new();
                    copy.apply(obj);
                    *value = Value::Object(Some(copy));
                }
                Value::Array(Some(array)) => {
                    let copy = Array::new();
                    for element in array.elements() {
                        let child = Data::new();
                        child.apply(&element);
                        copy.push(Some(&child));
                    }
                    *value = Value::Array(Some(copy));
                }
                _ => {}
            }
        }
        #[cfg(debug_assertions)]
        DATA_WRITE_LOCKS.with(|n| n.set(n.get() + 1));
        let mut inner = self.inner.borrow_mut();
        let parent = Arc::downgrade(&self.inner);
        if inner.items.is_empty() {
            // `src` names are unique; populate an empty target in one batch
            // without probing or resizing the name index mid-copy.
            inner.items.reserve(copies.len());
            if copies.len() > INDEX_MIN {
                let mut index = NameIndex::with_capacity_and_hasher(
                    copies.len(),
                    BuildHasherDefault::default(),
                );
                for (name, value) in copies {
                    let node = Arc::new(ItemNode::new(
                        name,
                        ItemInner::create(Slot::User, value, parent.clone()),
                    ));
                    node.pos.store(inner.items.len(), Ordering::Relaxed);
                    index_insert(&mut index, Arc::clone(&node));
                    inner.items.push(node);
                }
                inner.index = Some(index);
            } else {
                for (name, value) in copies {
                    let node = Arc::new(ItemNode::new(
                        name,
                        ItemInner::create(Slot::User, value, parent.clone()),
                    ));
                    node.pos.store(inner.items.len(), Ordering::Relaxed);
                    inner.items.push(node);
                }
            }
            return;
        }
        for (name, value) in copies {
            if let Some(item) = inner.find_hashed(name.hash, name.bytes()) {
                item.borrow_mut().write(Slot::User, value);
            } else {
                let item = ItemInner::create(Slot::User, value, parent.clone());
                inner.push(Arc::new(ItemNode::new(name, item)));
            }
        }
    }

    pub fn erase(&self, name: &str) {
        let mut inner = self.inner.borrow_mut();
        let Some(item) = inner.find(name).cloned() else {
            return;
        };
        inner.remove(&item);
        drop(inner);
        item.borrow_mut().parent = None;
    }

    pub fn clear(&self) {
        let inner = self.inner.borrow();
        for item in &inner.items {
            item.borrow_mut().user = None;
        }
    }

    pub fn first(&self) -> Option<Item> {
        self.inner
            .borrow()
            .items
            .first()
            .map(|item| Item::from_rc(Arc::clone(item)))
    }

    /// Runs `f` on the named item under the object's read lock, without
    /// taking a handle to it (#1453).
    fn read_item<R>(&self, name: &str, f: impl FnOnce(&ItemInner) -> R) -> Option<R> {
        let inner = self.inner.borrow();
        inner.find(name).map(|item| f(&item.borrow()))
    }

    /// Runs `f` mutably on the named item under the object's read lock,
    /// without cloning an `Item` handle (#6576).
    fn write_item<R>(&self, name: &str, f: impl FnOnce(&mut ItemInner) -> R) -> Option<R> {
        let inner = self.inner.borrow();
        inner.find(name).map(|item| f(&mut item.borrow_mut()))
    }

    /// The stable C string of the named item's user (`slot` 0), default
    /// (1) or autoselect (2) value, read under the object's read lock
    /// without taking a handle to the item (#3215).
    pub(crate) fn string_ptr(&self, name: &str, slot: u8) -> Option<*const std::ffi::c_char> {
        let slot = match slot {
            1 => Slot::Default,
            2 => Slot::Autoselect,
            _ => Slot::User,
        };
        self.read_item(name, |item| item.slot_string_ptr(slot))
    }

    pub fn item(&self, name: &str) -> Option<Item> {
        self.inner.borrow().find(name).map(|item| {
            #[cfg(debug_assertions)]
            ITEM_HANDLES.with(|n| n.set(n.get() + 1));
            Item::from_rc(Arc::clone(item))
        })
    }

    pub fn set_vec2(&self, name: &str, val: Vec2) {
        self.set_vec(
            name,
            Slot::User,
            &[("x", f64::from(val.x)), ("y", f64::from(val.y))],
        );
    }

    pub fn set_vec3(&self, name: &str, val: Vec3) {
        self.set_vec(
            name,
            Slot::User,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
            ],
        );
    }

    pub fn set_vec4(&self, name: &str, val: Vec4) {
        self.set_vec(
            name,
            Slot::User,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
                ("w", f64::from(val.w)),
            ],
        );
    }

    pub fn set_quat(&self, name: &str, val: Quat) {
        self.set_vec(
            name,
            Slot::User,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
                ("w", f64::from(val.w)),
            ],
        );
    }

    pub fn set_default_vec2(&self, name: &str, val: Vec2) {
        self.set_vec(
            name,
            Slot::Default,
            &[("x", f64::from(val.x)), ("y", f64::from(val.y))],
        );
    }

    pub fn set_default_vec3(&self, name: &str, val: Vec3) {
        self.set_vec(
            name,
            Slot::Default,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
            ],
        );
    }

    pub fn set_default_vec4(&self, name: &str, val: Vec4) {
        self.set_vec(
            name,
            Slot::Default,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
                ("w", f64::from(val.w)),
            ],
        );
    }

    pub fn set_default_quat(&self, name: &str, val: Quat) {
        self.set_vec(
            name,
            Slot::Default,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
                ("w", f64::from(val.w)),
            ],
        );
    }

    pub fn set_autoselect_vec2(&self, name: &str, val: Vec2) {
        self.set_vec(
            name,
            Slot::Autoselect,
            &[("x", f64::from(val.x)), ("y", f64::from(val.y))],
        );
    }

    pub fn set_autoselect_vec3(&self, name: &str, val: Vec3) {
        self.set_vec(
            name,
            Slot::Autoselect,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
            ],
        );
    }

    pub fn set_autoselect_vec4(&self, name: &str, val: Vec4) {
        self.set_vec(
            name,
            Slot::Autoselect,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
                ("w", f64::from(val.w)),
            ],
        );
    }

    pub fn set_autoselect_quat(&self, name: &str, val: Quat) {
        self.set_vec(
            name,
            Slot::Autoselect,
            &[
                ("x", f64::from(val.x)),
                ("y", f64::from(val.y)),
                ("z", f64::from(val.z)),
                ("w", f64::from(val.w)),
            ],
        );
    }

    pub fn get_vec2(&self, name: &str) -> Option<Vec2> {
        Some(self.get_obj(name)?.read_vec2())
    }

    pub fn get_vec3(&self, name: &str) -> Option<Vec3> {
        Some(self.get_obj(name)?.read_vec3())
    }

    pub fn get_vec4(&self, name: &str) -> Option<Vec4> {
        Some(self.get_obj(name)?.read_vec4())
    }

    pub fn get_quat(&self, name: &str) -> Option<Quat> {
        let vec = self.get_obj(name)?.read_vec4();
        Some(Quat {
            x: vec.x,
            y: vec.y,
            z: vec.z,
            w: vec.w,
        })
    }

    pub fn get_default_vec2(&self, name: &str) -> Option<Vec2> {
        Some(self.get_default_obj(name)?.read_vec2())
    }

    pub fn get_default_vec3(&self, name: &str) -> Option<Vec3> {
        Some(self.get_default_obj(name)?.read_vec3())
    }

    pub fn get_default_vec4(&self, name: &str) -> Option<Vec4> {
        Some(self.get_default_obj(name)?.read_vec4())
    }

    pub fn get_default_quat(&self, name: &str) -> Option<Quat> {
        let vec = self.get_default_obj(name)?.read_vec4();
        Some(Quat {
            x: vec.x,
            y: vec.y,
            z: vec.z,
            w: vec.w,
        })
    }

    pub fn get_autoselect_vec2(&self, name: &str) -> Option<Vec2> {
        Some(self.get_autoselect_obj(name)?.read_vec2())
    }

    pub fn get_autoselect_vec3(&self, name: &str) -> Option<Vec3> {
        Some(self.get_autoselect_obj(name)?.read_vec3())
    }

    pub fn get_autoselect_vec4(&self, name: &str) -> Option<Vec4> {
        Some(self.get_autoselect_obj(name)?.read_vec4())
    }

    pub fn get_autoselect_quat(&self, name: &str) -> Option<Quat> {
        let vec = self.get_autoselect_obj(name)?.read_vec4();
        Some(Quat {
            x: vec.x,
            y: vec.y,
            z: vec.z,
            w: vec.w,
        })
    }

    pub fn set_fps(&self, name: &str, fps: Fps, option: Option<&str>) {
        self.set_obj(name, Some(&make_fps(fps, option)));
    }

    pub fn set_default_fps(&self, name: &str, fps: Fps, option: Option<&str>) {
        self.set_default_obj(name, Some(&make_fps(fps, option)));
    }

    pub fn set_autoselect_fps(&self, name: &str, fps: Fps, option: Option<&str>) {
        self.set_autoselect_obj(name, Some(&make_fps(fps, option)));
    }

    pub fn get_fps(&self, name: &str, read_option: bool) -> FpsRead {
        match self.get_obj(name) {
            Some(obj) => obj.read_fps(read_option),
            None => FpsRead {
                ok: false,
                fps: None,
                option: None,
            },
        }
    }

    pub fn get_default_fps(&self, name: &str, read_option: bool) -> FpsRead {
        match self.get_default_obj(name) {
            Some(obj) => obj.read_fps(read_option),
            None => FpsRead {
                ok: false,
                fps: None,
                option: None,
            },
        }
    }

    pub fn get_autoselect_fps(&self, name: &str, read_option: bool) -> FpsRead {
        match self.get_autoselect_obj(name) {
            Some(obj) => obj.read_fps(read_option),
            None => FpsRead {
                ok: false,
                fps: None,
                option: None,
            },
        }
    }

    /// Reads a frames object. `read_option` is false when the caller passed a
    /// null option pointer.
    pub fn read_fps(&self, read_option: bool) -> FpsRead {
        let inner = self.inner.borrow();
        if read_option && let Some(opt) = inner.find("option") {
            return FpsRead {
                ok: true,
                fps: None,
                option: Some(opt.borrow().user_string()),
            };
        }
        let (Some(num_item), Some(den_item)) = (inner.find("numerator"), inner.find("denominator"))
        else {
            return FpsRead {
                ok: false,
                fps: None,
                option: None,
            };
        };
        let numerator = clamp_u32(num_item.borrow().user_int());
        let denominator = clamp_u32(den_item.borrow().user_int());
        let fps = Fps {
            numerator,
            denominator,
        };
        FpsRead {
            ok: numerator != 0 && denominator != 0,
            fps: Some(fps),
            option: None,
        }
    }

    pub(crate) fn option_ptr(&self) -> *const std::ffi::c_char {
        self.read_item("option", |item| item.slot_string_ptr(Slot::User))
            .unwrap_or(std::ptr::null())
    }

    pub(crate) fn json_ptr(&self) -> *const std::ffi::c_char {
        self.inner
            .borrow()
            .json
            .as_ref()
            .map(|text| text.as_ptr())
            .unwrap_or(std::ptr::null())
    }

    fn set_slot(&self, name: &str, slot: Slot, value: Value) {
        // The lookup and the push are one step under the write lock, so two
        // threads that set the same new name make one item (#1451). The
        // item lock comes second, in the usual order.
        let bytes = name_bytes(name);
        let hash = name_hash(bytes);
        #[cfg(debug_assertions)]
        DATA_WRITE_LOCKS.with(|n| n.set(n.get() + 1));
        let mut inner = self.inner.borrow_mut();
        if let Some(item) = inner.find_hashed(hash, bytes) {
            item.borrow_mut().write(slot, value);
            return;
        }
        // A fresh default still has to record the type. `write` on an empty
        // item does that. Autoselect and user do too.
        let item = ItemInner::create(slot, value, Arc::downgrade(&self.inner));
        // The name's bytes and hash are the ones the lookup above already
        // computed, so a new item hashes its name once, not twice (#1453).
        inner.push(Arc::new(ItemNode::new_with_hash(bytes, hash, item)));
    }

    fn set_vec(&self, name: &str, slot: Slot, pairs: &[(&str, f64)]) {
        let obj = Data::new();
        {
            let mut inner = obj.inner.borrow_mut();
            let parent = Arc::downgrade(&obj.inner);
            for &(key, value) in pairs {
                let bytes = name_bytes(key);
                let hash = name_hash(bytes);
                let item = ItemInner::create(Slot::User, Value::Double(value), parent.clone());
                inner.push(Arc::new(ItemNode::new_with_hash(bytes, hash, item)));
            }
        }
        self.set_slot(name, slot, Value::Object(Some(obj)));
    }

    fn read_vec2(&self) -> Vec2 {
        let inner = self.inner.borrow();
        let x = inner.find("x").map_or(0.0, |i| i.borrow().user_double()) as f32;
        let y = inner.find("y").map_or(0.0, |i| i.borrow().user_double()) as f32;
        Vec2 { x, y }
    }

    fn read_vec3(&self) -> Vec3 {
        let inner = self.inner.borrow();
        let x = inner.find("x").map_or(0.0, |i| i.borrow().user_double()) as f32;
        let y = inner.find("y").map_or(0.0, |i| i.borrow().user_double()) as f32;
        let z = inner.find("z").map_or(0.0, |i| i.borrow().user_double()) as f32;
        Vec3 { x, y, z, w: 0.0 }
    }

    fn read_vec4(&self) -> Vec4 {
        let inner = self.inner.borrow();
        let x = inner.find("x").map_or(0.0, |i| i.borrow().user_double()) as f32;
        let y = inner.find("y").map_or(0.0, |i| i.borrow().user_double()) as f32;
        let z = inner.find("z").map_or(0.0, |i| i.borrow().user_double()) as f32;
        let w = inner.find("w").map_or(0.0, |i| i.borrow().user_double()) as f32;
        Vec4 { x, y, z, w }
    }

    fn dump(&self, pretty: bool, with_defaults: bool) -> String {
        self.refresh_json(pretty, with_defaults);
        self.last_json().unwrap_or_default()
    }

    /// Rebuilds the cached JSON text for `pretty` and `with_defaults`.
    ///
    /// The C ABI returns [`Self::json_ptr`] after this, so it must not build a
    /// `String` it would throw away (#1452).
    pub(crate) fn refresh_json(&self, pretty: bool, with_defaults: bool) {
        // Most often the text is about as long as the last one.
        let len = self
            .inner
            .borrow()
            .json
            .as_ref()
            .map_or(0, |text| text.as_bytes_with_nul().len());
        let text = json::dump_data(self, pretty, with_defaults, len);
        let mut inner = self.inner.borrow_mut();
        inner.json = text;
    }

    /// Adds the members that a dump writes to `out`, as they are now, and
    /// their names to `names`. The texts and children are shared, not copied,
    /// and no lock is held after this: a child can be this object's parent in
    /// another thread's call. The items are not kept: `obs_data_item_release`
    /// tells its caller whether that was the last reference.
    pub(crate) fn push_dump_items(
        &self,
        with_defaults: bool,
        out: &mut Vec<DumpItem>,
        names: &mut Vec<u8>,
    ) {
        for node in &self.inner.borrow().items {
            let item = node.borrow();
            if !with_defaults && item.user.is_none() {
                continue;
            }
            let value = match item.ty {
                Type::Null => continue,
                Type::String => match item.front() {
                    Some(Value::String(text)) => DumpValue::String(Some(text.clone())),
                    _ => DumpValue::String(None),
                },
                Type::Number => match item.user_numtype() {
                    NumType::Int => DumpValue::Int(item.user_int()),
                    _ => {
                        let value = item.user_double();
                        // C omits a real that Jansson cannot represent,
                        // keeping other settings.
                        if !value.is_finite() {
                            continue;
                        }
                        DumpValue::Real(value)
                    }
                },
                Type::Boolean => DumpValue::Bool(item.user_bool()),
                Type::Object => DumpValue::Object(item.user_obj()),
                Type::Array => DumpValue::Array(item.user_array()),
            };
            let start = names.len();
            names.extend_from_slice(node.name.bytes());
            out.push(DumpItem {
                name: start..names.len(),
                value,
            });
        }
    }
}

impl Default for Data {
    fn default() -> Self {
        Self::new()
    }
}

/// A member of an object that is being dumped.
pub(crate) struct DumpItem {
    /// Where its name is in the dump's names.
    pub(crate) name: std::ops::Range<usize>,
    pub(crate) value: DumpValue,
}

pub(crate) enum DumpValue {
    /// `None` is the empty string.
    String(Option<Text>),
    Int(i64),
    /// Finite.
    Real(f64),
    Bool(bool),
    Object(Option<Data>),
    Array(Option<Array>),
}

fn make_fps(fps: Fps, option: Option<&str>) -> Data {
    let obj = Data::new();
    if let Some(option) = option {
        obj.set_string("option", Some(option));
    } else {
        obj.set_double("numerator", f64::from(fps.numerator));
        obj.set_double("denominator", f64::from(fps.denominator));
    }
    obj
}

fn clamp_u32(value: i64) -> u32 {
    if value < 0 {
        0
    } else if value > u32::MAX as i64 {
        u32::MAX
    } else {
        value as u32
    }
}

fn with_ext(path: &Path, ext: &str) -> PathBuf {
    let ext = if ext.starts_with('.') {
        ext.to_string()
    } else {
        format!(".{ext}")
    };
    let mut text = path.as_os_str().to_os_string();
    text.push(ext);
    PathBuf::from(text)
}

fn read_utf8(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let bytes = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        &bytes[..]
    };
    if bytes.is_empty() {
        return None;
    }
    Some(std::str::from_utf8(bytes).ok()?.to_owned())
}

fn replace_file(dest: &Path, from: &Path, backup: Option<&Path>) -> bool {
    if let Some(backup) = backup
        && dest.exists()
    {
        let _ = std::fs::remove_file(backup);
        if std::fs::rename(dest, backup).is_err() {
            return false;
        }
    }
    if dest.exists() && std::fs::remove_file(dest).is_err() {
        return false;
    }
    std::fs::rename(from, dest).is_ok()
}

pub(crate) struct ArrayInner {
    items: Vec<Data>,
}

/// A list of objects. Cloning addrefs; dropping releases.
#[derive(Clone)]
pub struct Array {
    pub(crate) inner: Arc<RwLock<ArrayInner>>,
}

impl Array {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(ArrayInner { items: Vec::new() })),
        }
    }

    pub fn count(&self) -> usize {
        self.inner.borrow().items.len()
    }

    pub fn count_of(array: Option<&Array>) -> usize {
        array.map(Array::count).unwrap_or(0)
    }

    pub fn item(&self, idx: usize) -> Option<Data> {
        self.inner.borrow().items.get(idx).cloned()
    }

    pub fn push(&self, obj: Option<&Data>) -> usize {
        let Some(obj) = obj else {
            return 0;
        };
        let mut inner = self.inner.borrow_mut();
        inner.items.push(obj.clone());
        inner.items.len() - 1
    }

    pub fn push_of(array: Option<&Array>, obj: Option<&Data>) -> usize {
        match array {
            Some(array) => array.push(obj),
            None => 0,
        }
    }

    pub fn insert(&self, idx: usize, obj: Option<&Data>) {
        let Some(obj) = obj else {
            return;
        };
        let mut inner = self.inner.borrow_mut();
        if idx > inner.items.len() {
            return;
        }
        inner.items.insert(idx, obj.clone());
    }

    pub fn push_array(&self, other: &Array) {
        let extra = other.elements();
        self.inner.borrow_mut().items.extend(extra);
    }

    pub fn erase(&self, idx: usize) {
        let mut inner = self.inner.borrow_mut();
        if idx < inner.items.len() {
            inner.items.remove(idx);
        }
    }

    pub(crate) fn push_elements(&self, out: &mut Vec<Data>) {
        out.extend_from_slice(&self.inner.borrow().items);
    }

    pub fn elements(&self) -> Vec<Data> {
        self.inner.borrow().items.clone()
    }

    /// Visits each element. A push from the callback is visited.
    pub fn enum_with(&self, mut callback: impl FnMut(&Data)) {
        let mut idx = 0;
        loop {
            let element = {
                let inner = self.inner.borrow();
                if idx >= inner.items.len() {
                    break;
                }
                inner.items[idx].clone()
            };
            callback(&element);
            idx += 1;
        }
    }
}

impl Default for Array {
    fn default() -> Self {
        Self::new()
    }
}

// libobs uses settings objects on several threads (#1451).
const _: () = {
    const fn shareable<T: Send + Sync>() {}
    shareable::<Data>();
    shareable::<Item>();
    shareable::<Array>();
};
