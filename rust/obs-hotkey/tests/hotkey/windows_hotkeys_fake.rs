//! The fake host the `windows_hotkeys` Tier 1 and Tier 3 tests drive: every
//! method of [`Host`] is a knob or a recording double, so a test can see the
//! order the core asks for the platform's steps in ([`Fake::trace`]).
//!
//! The trace names are the vocabulary the C oracle
//! (`rust/obs-c-oracle/oracle/windows_hotkeys_windows.c`) records too, so
//! the parity test compares the two traces as they are. Only calls go into
//! it: a platform-context read is a field access and `dstr_is_empty()` is a
//! pure check, so neither records anything; `dstr_free()` and `dstr_cat()`
//! are inline in the C and record the `bfree`/`dstr_cat` their bodies make.
//! The strings a `dstr` holds are compared as values, not through the trace.

use obs_hotkey::windows_hotkeys::{Host, OBS_KEY_LAST_VALUE};
use obs_hotkey::windows_keys::{self as wk, OBS_KEY_CONTROL, OBS_KEY_NONE};

/// `struct dstr`: the bytes it holds (`array`/`len` in the C).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FakeDstr(pub Vec<u8>);

impl FakeDstr {
    /// The text as a string.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }
}

/// The fake host. Its public fields are the knobs a test turns; everything
/// the core did lands in [`Fake::trace`].
#[derive(Debug)]
pub struct Fake {
    /// Every step the core asked for, in order.
    pub trace: Vec<String>,
    /// `obs->hotkeys.platform_context`: the allocated table's id, or `None`.
    /// Only one platform exists; `bzalloc` hands back its id.
    pub platform_context: Option<u32>,
    /// The platform's `vk_codes`, indexed by key.
    pub platform_table: Vec<i32>,
    /// `obs->hotkeys.translations[key]` for the keys under test.
    pub translations: Vec<(i32, Vec<u8>)>,
    /// Whether the left Windows key is down (`GetAsyncKeyState(VK_LWIN)`).
    pub left_win_down: bool,
    /// Whether the right Windows key is down (`GetAsyncKeyState(VK_RWIN)`).
    pub right_win_down: bool,
    /// `GetAsyncKeyState()` of any other virtual key.
    pub normal_key_state: i16,
    /// Whether `GetKeyNameTextW()` succeeds (returns non-zero).
    pub key_name_text_succeeds: bool,
    /// Whether a successful `GetKeyNameTextW()` leaves the name empty.
    pub key_name_text_empty: bool,
    /// How often the `vk_codes` table was asked for by `to_virtual_key()`.
    pub vk_codes_calls: usize,
    /// Whether the last `bzalloc` allocated.
    pub allocated: bool,
}

impl Fake {
    /// A clean host: no platform, both Windows keys up, `GetKeyNameTextW()`
    /// succeeding with a name.
    pub fn new() -> Fake {
        Fake {
            trace: Vec::new(),
            platform_context: None,
            platform_table: vec![0; OBS_KEY_LAST_VALUE],
            translations: Vec::new(),
            left_win_down: false,
            right_win_down: false,
            normal_key_state: 0,
            key_name_text_succeeds: true,
            key_name_text_empty: false,
            vk_codes_calls: 0,
            allocated: false,
        }
    }

    /// Install `platform` as `obs->hotkeys.platform_context`, with
    /// `vk_codes` filled from the real key map, as the platform init (or
    /// the oracle's reset) leaves it.
    pub fn install_platform(&mut self) {
        self.platform_table = (0..OBS_KEY_LAST_VALUE)
            .filter_map(|k| i32::try_from(k).ok())
            .map(wk::virtual_key)
            .collect();
        self.platform_context = Some(1);
        self.allocated = true;
    }

    /// Set the translation of `key`.
    pub fn set_translation(&mut self, key: i32, text: &str) {
        self.translations.push((key, text.as_bytes().to_vec()));
    }

    fn stored_translation(&self, key: i32) -> Option<&[u8]> {
        self.translations
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, text)| text.as_slice())
    }

    /// How many events start with `prefix`.
    pub fn count_prefix(&self, prefix: &str) -> usize {
        self.trace.iter().filter(|e| e.starts_with(prefix)).count()
    }

    fn event(&mut self, event: String) {
        self.trace.push(event);
    }

    fn text_of(bytes: Option<&[u8]>) -> String {
        match bytes {
            Some(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            None => "null".to_owned(),
        }
    }
}

impl Default for Fake {
    fn default() -> Fake {
        Fake::new()
    }
}

impl Host for Fake {
    type Hotkeys = u32;
    type Platform = u32;
    type Dstr = FakeDstr;

    fn bzalloc(&mut self, size: usize) -> Option<u32> {
        self.event(format!("bzalloc:{size}"));
        self.platform_table = vec![0; OBS_KEY_LAST_VALUE];
        self.platform_context = Some(1);
        self.allocated = true;
        Some(1)
    }

    fn bfree(&mut self, ptr: Option<u32>) {
        self.event("bfree".to_owned());
        if ptr.is_some() {
            self.platform_context = None;
            self.allocated = false;
        }
    }

    fn platform_context(&self, _hotkeys: u32) -> Option<u32> {
        self.platform_context
    }

    fn set_platform_context(&mut self, _hotkeys: u32, platform: Option<u32>) {
        self.platform_context = platform;
    }

    fn set_vk_code(&mut self, _platform: u32, key: i32, vk: i32) {
        if let Ok(index) = usize::try_from(key)
            && let Some(slot) = self.platform_table.get_mut(index)
        {
            *slot = vk;
        }
    }

    fn virtual_key(&mut self, key: i32) -> i32 {
        let vk = wk::virtual_key(key);
        self.event(format!("virtual_key:{key}:{vk}"));
        vk
    }

    fn either_win(&mut self, key: i32) -> bool {
        let either = wk::either_win(key);
        self.event(format!("either_win:{key}:{}", either as u8));
        either
    }

    fn name(&mut self, key: i32) -> wk::Name {
        let name = wk::name(key);
        let (route, number) = match name {
            wk::Name::None => (0, 0),
            wk::Name::F(number) => (1, number),
            wk::Name::Mouse(number) => (2, number),
            wk::Name::Pause => (3, 0),
            wk::Name::Meta => (4, 0),
            wk::Name::System => (5, 0),
        };
        self.event(format!("name:{key}:{route}:{number}"));
        name
    }

    fn scan_code(&mut self, vk: i32, mapped: u32) -> u32 {
        let scan_code = wk::scan_code(vk, mapped);
        self.event(format!("scan_code:{vk}:{mapped}:{scan_code}"));
        scan_code
    }

    fn system_name(&mut self, key: i32, scan_code: u32) -> bool {
        let system = wk::system_name(key, scan_code);
        self.event(format!("system_name:{key}:{scan_code}:{}", system as u8));
        system
    }

    fn key_from_virtual_key(&mut self, code: i32) -> i32 {
        let key = match self.platform_context {
            Some(_) => wk::from_virtual(&self.platform_table, code),
            None => OBS_KEY_NONE,
        };
        self.event(format!("from_virtual_key:{code}:{key}"));
        key
    }

    fn to_virtual_key(&mut self, key: i32) -> i32 {
        let mut asked = false;
        let vk = {
            let platform_context = self.platform_context;
            let table = self.platform_table.as_slice();
            wk::to_virtual(key, || {
                asked = true;
                if platform_context.is_some() {
                    table
                } else {
                    &[]
                }
            })
        };
        if asked {
            self.vk_codes_calls += 1;
        }
        self.event(format!("to_virtual_key:{key}:{vk}"));
        vk
    }

    fn combination(
        &mut self,
        modifiers: u32,
        key: i32,
        keys: &mut [i32; wk::COMBINATION_MAX],
    ) -> usize {
        let combination = wk::combination(modifiers, key);
        let parts = combination.keys();
        for (slot, part) in keys.iter_mut().zip(parts.iter()) {
            *slot = *part;
        }
        self.event(format!("combination:{modifiers}:{key}:{}", parts.len()));
        parts.len()
    }

    fn get_async_key_state(&mut self, vk: i32) -> i16 {
        self.event(format!("get_async_key_state:{vk}"));
        if vk == wk::VK_LWIN {
            i16::from(self.left_win_down) << 15
        } else if vk == wk::VK_RWIN {
            i16::from(self.right_win_down) << 15
        } else {
            self.normal_key_state
        }
    }

    fn map_virtual_key(&mut self, vk: i32, type_: u32) -> u32 {
        self.event(format!("map_virtual_key:{vk}:{type_}"));
        vk.cast_unsigned().wrapping_add(1)
    }

    fn get_key_name_text_w(&mut self, scan_code: u32, name: &mut [u16; 128]) -> i32 {
        self.event(format!("get_key_name_text_w:{scan_code}"));
        if !self.key_name_text_succeeds {
            return 0;
        }
        if self.key_name_text_empty {
            return 1;
        }
        let text = format!("name-{scan_code}");
        let wide: Vec<u16> = text.encode_utf16().collect();
        let len = wide.len();
        for (slot, unit) in name.iter_mut().zip(wide.iter()) {
            *slot = *unit;
        }
        i32::try_from(len).unwrap_or(0)
    }

    fn translation(&mut self, key: i32) -> Option<Vec<u8>> {
        // A field read of `obs->hotkeys.translations[key]`: the one step the
        // C does not route through a recording double, so neither side
        // records it.
        self.stored_translation(key).map(<[u8]>::to_vec)
    }

    fn get_hotkey_translation(
        &mut self,
        key: i32,
        def: &'static core::ffi::CStr,
    ) -> Option<Vec<u8>> {
        let def_bytes = def.to_bytes();
        let text = if key == OBS_KEY_NONE {
            None
        } else {
            Some(
                self.stored_translation(key)
                    .map(<[u8]>::to_vec)
                    .unwrap_or_else(|| def_bytes.to_vec()),
            )
        };
        self.event(format!(
            "get_hotkey_translation:{key}:{}:{}",
            String::from_utf8_lossy(def_bytes),
            Self::text_of(text.as_deref())
        ));
        text
    }

    fn key_to_name(&mut self, key: i32) -> Option<Vec<u8>> {
        let text = if key == OBS_KEY_CONTROL {
            Vec::new()
        } else {
            format!("key-name-{key}").into_bytes()
        };
        self.event(format!(
            "key_to_name:{key}:{}",
            String::from_utf8_lossy(&text)
        ));
        Some(text)
    }

    fn dstr_printf_f(&mut self, str: &mut FakeDstr, number: i32) {
        let text = format!("F{number}");
        self.event(format!("dstr_printf:{text}"));
        str.0 = text.into_bytes();
    }

    fn dstr_printf_mouse(&mut self, str: &mut FakeDstr, number: i32) {
        let text = format!("Mouse {number}");
        self.event(format!("dstr_printf:{text}"));
        str.0 = text.into_bytes();
    }

    fn dstr_copy(&mut self, str: &mut FakeDstr, array: Option<&[u8]>) {
        let text = Self::text_of(array);
        self.event(format!("dstr_copy:{text}"));
        str.0 = array.map(<[u8]>::to_vec).unwrap_or_default();
    }

    fn dstr_from_wcs(&mut self, str: &mut FakeDstr, wstr: &[u16]) {
        let end = wstr
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(wstr.len());
        let text_bytes = wstr[..end]
            .iter()
            .map(|&unit| u8::try_from(unit).unwrap_or(b'?'))
            .collect::<Vec<u8>>();
        // The fixture writes ASCII only; record the same bytes.
        let stored: Vec<u8> = match String::from_utf16(&wstr[..end]) {
            Ok(text) => text.into_bytes(),
            Err(_) => text_bytes,
        };
        self.event(format!(
            "dstr_from_wcs:{}",
            String::from_utf8_lossy(&stored)
        ));
        str.0 = stored;
    }

    fn dstr_is_empty(&self, str: &FakeDstr) -> bool {
        str.0.is_empty()
    }

    fn dstr_cat(&mut self, str: &mut FakeDstr, array: &[u8]) {
        if array.is_empty() {
            return;
        }
        self.event(format!("dstr_cat:{}", String::from_utf8_lossy(array)));
        str.0.extend_from_slice(array);
    }

    fn dstr_cat_dstr(&mut self, str: &mut FakeDstr, other: &FakeDstr) {
        self.event(format!(
            "dstr_cat_dstr:{}",
            String::from_utf8_lossy(&other.0)
        ));
        str.0.extend_from_slice(&other.0);
    }

    fn dstr_free(&mut self, str: &mut FakeDstr) {
        // The inline dstr_free() calls bfree() even on an empty dstr.
        self.event("bfree".to_owned());
        str.0.clear();
    }
}
