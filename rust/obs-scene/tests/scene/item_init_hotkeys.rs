//! Tier 1 mirrors test_sceneitem_init_hotkeys.c through the safe core. The
//! model is the scene source's hotkey data (a map from key to a binding
//! array), the two templates, the item's id and pair field, and a hotkey
//! table the registration adds to, loading each side's binding from the
//! hotkey data by name as `obs_hotkey_pair_register_source()` does. Every
//! read and call is logged in order. The real hotkeys, bindings and saves
//! stay Tier 2 and Tier 3.

use obs_scene::item_init_hotkeys::{InitHotkeys, init_hotkeys};
use proptest::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    HotkeyData,
    ReleaseData,
    ItemId,
    Template(bool),
    GetArray(Vec<u8>),
    SetArray(Vec<u8>, u32),
    Release(u32),
    Register {
        show: Vec<u8>,
        show_desc: Option<Vec<u8>>,
        hide: Vec<u8>,
        hide_desc: Option<Vec<u8>>,
    },
    SetPair(usize),
}
use Call::*;

/// A registered pair, with the binding each side loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pair {
    show: Vec<u8>,
    show_desc: Option<Vec<u8>>,
    show_binding: Option<u32>,
    hide: Vec<u8>,
    hide_desc: Option<Vec<u8>>,
    hide_binding: Option<u32>,
}

#[derive(Clone, Debug)]
struct Model {
    /// The hotkey data: key to binding array (an id standing for a key).
    data: BTreeMap<Vec<u8>, u32>,
    show_template: Option<Vec<u8>>,
    hide_template: Option<Vec<u8>>,
    id: i64,
    pair: Option<usize>,
    pairs: Vec<Pair>,
    /// Arrays handed out and not yet released.
    held: Vec<u32>,
    /// References on the hotkey data handed out and not yet released.
    data_refs: u32,
    log: Vec<Call>,
}

impl Model {
    fn new(id: i64) -> Self {
        Self {
            data: BTreeMap::new(),
            show_template: Some(b"Show %1".to_vec()),
            hide_template: Some(b"Hide %1".to_vec()),
            id,
            pair: None,
            pairs: Vec::new(),
            held: Vec::new(),
            data_refs: 0,
            log: Vec::new(),
        }
    }

    fn with(mut self, key: &str, binding: u32) -> Self {
        self.data.insert(key.as_bytes().to_vec(), binding);
        self
    }

    fn templates(mut self, show: Option<&str>, hide: Option<&str>) -> Self {
        self.show_template = show.map(|t| t.as_bytes().to_vec());
        self.hide_template = hide.map(|t| t.as_bytes().to_vec());
        self
    }

    fn run(&mut self, name: Option<&str>) {
        init_hotkeys(self, name.map(str::as_bytes));
        assert_eq!(self.data_refs, 0, "hotkey data reference leaked");
    }

    fn registered(&self) -> &Pair {
        assert_eq!(self.pairs.len(), 1);
        &self.pairs[0]
    }
}

/// The hotkey data stand-in: one per model.
#[derive(Clone, Copy)]
struct Data;

impl InitHotkeys for Model {
    type Data = Data;
    type Array = u32;

    fn hotkey_data(&mut self) -> Data {
        self.log.push(HotkeyData);
        self.data_refs += 1;
        Data
    }
    fn release_data(&mut self, _data: Data) {
        assert!(self.data_refs > 0, "released hotkey data not held");
        self.data_refs -= 1;
        self.log.push(ReleaseData);
    }
    fn item_id(&mut self) -> i64 {
        self.log.push(ItemId);
        self.id
    }
    fn template(&mut self, show: bool) -> Option<Vec<u8>> {
        self.log.push(Template(show));
        if show {
            self.show_template.clone()
        } else {
            self.hide_template.clone()
        }
    }
    fn get_array(&mut self, _data: Data, key: &[u8]) -> Option<u32> {
        assert!(self.data_refs > 0, "hotkey data read without a reference");
        self.log.push(GetArray(key.to_vec()));
        let array = self.data.get(key).copied();
        if let Some(a) = array {
            self.held.push(a);
        }
        array
    }
    fn set_array(&mut self, _data: Data, key: &[u8], array: &u32) {
        assert!(self.held.contains(array), "set with an array not held");
        assert!(
            self.data_refs > 0,
            "hotkey data written without a reference"
        );
        self.log.push(SetArray(key.to_vec(), *array));
        self.data.insert(key.to_vec(), *array);
    }
    fn release_array(&mut self, array: u32) {
        let at = self
            .held
            .iter()
            .position(|&a| a == array)
            .expect("released an array not held");
        self.held.remove(at);
        self.log.push(Release(array));
    }
    fn register(
        &mut self,
        show: &[u8],
        show_desc: Option<&[u8]>,
        hide: &[u8],
        hide_desc: Option<&[u8]>,
    ) -> usize {
        self.log.push(Register {
            show: show.to_vec(),
            show_desc: show_desc.map(<[u8]>::to_vec),
            hide: hide.to_vec(),
            hide_desc: hide_desc.map(<[u8]>::to_vec),
        });
        self.pairs.push(Pair {
            show: show.to_vec(),
            show_desc: show_desc.map(<[u8]>::to_vec),
            show_binding: self.data.get(show).copied(),
            hide: hide.to_vec(),
            hide_desc: hide_desc.map(<[u8]>::to_vec),
            hide_binding: self.data.get(hide).copied(),
        });
        40 + self.pairs.len()
    }
    fn set_pair(&mut self, pair: usize) {
        self.log.push(SetPair(pair));
        self.pair = Some(pair);
    }
}

fn b(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

fn some(s: &str) -> Option<Vec<u8>> {
    Some(b(s))
}

#[test]
fn pair_named_after_the_item_id() {
    let mut m = Model::new(3);
    m.run(Some("init-child"));
    let pair = m.registered().clone();
    assert_eq!(pair.show, b("libobs.show_scene_item.3"));
    assert_eq!(pair.hide, b("libobs.hide_scene_item.3"));
    assert_eq!(pair.show_desc, some("Show init-child"));
    assert_eq!(pair.hide_desc, some("Hide init-child"));
    assert_eq!(pair.show_binding, None);
    assert_eq!(pair.hide_binding, None);
    assert_eq!(m.pair, Some(41));
    assert!(m.held.is_empty());
}

#[test]
fn every_call_in_the_original_order() {
    let mut m = Model::new(1)
        .with("libobs.show_scene_item.n", 5)
        .with("libobs.hide_scene_item.n", 6);
    m.run(Some("n"));
    assert_eq!(
        m.log,
        vec![
            HotkeyData,
            ItemId,
            Template(true),
            Template(false),
            GetArray(b("libobs.show_scene_item.n")),
            SetArray(b("libobs.show_scene_item.1"), 5),
            Release(5),
            GetArray(b("libobs.hide_scene_item.n")),
            SetArray(b("libobs.hide_scene_item.1"), 6),
            Release(6),
            ReleaseData,
            Register {
                show: b("libobs.show_scene_item.1"),
                show_desc: some("Show n"),
                hide: b("libobs.hide_scene_item.1"),
                hide_desc: some("Hide n"),
            },
            SetPair(41),
        ]
    );
}

#[test]
fn ids_print_as_signed_decimal() {
    for (id, text) in [
        (0, "0"),
        (-5, "-5"),
        (i64::MAX, "9223372036854775807"),
        (i64::MIN, "-9223372036854775808"),
    ] {
        let mut m = Model::new(id);
        m.run(Some("x"));
        let pair = m.registered();
        assert_eq!(pair.show, b(&format!("libobs.show_scene_item.{text}")));
        assert_eq!(pair.hide, b(&format!("libobs.hide_scene_item.{text}")));
    }
}

#[test]
fn descriptions_from_the_templates() {
    let mut m = Model::new(1).templates(Some("[%1] show %1"), Some("%1%1"));
    m.run(Some("a%1b"));
    assert_eq!(m.registered().show_desc, some("[a%1b] show a%1b"));
    assert_eq!(m.registered().hide_desc, some("a%1ba%1b"));

    let mut m = Model::new(1).templates(Some("no placeholder"), Some(""));
    m.run(Some("x"));
    assert_eq!(m.registered().show_desc, some("no placeholder"));
    assert_eq!(m.registered().hide_desc, None);

    let mut m = Model::new(1).templates(None, Some("%"));
    m.run(Some("x"));
    assert_eq!(m.registered().show_desc, None);
    assert_eq!(m.registered().hide_desc, some("%"));
}

/// A NULL name replaces `%1` with nothing and prints as `(null)` in the
/// legacy keys, as the C library's `%s` does.
#[test]
fn null_name() {
    let mut m = Model::new(2).with("libobs.hide_scene_item.(null)", 9);
    m.run(None);
    let pair = m.registered().clone();
    assert_eq!(pair.show_desc, some("Show "));
    assert_eq!(pair.hide_desc, some("Hide "));
    assert_eq!(pair.hide_binding, Some(9));
    assert!(
        m.log
            .contains(&GetArray(b("libobs.show_scene_item.(null)")))
    );
}

#[test]
fn legacy_bindings_migrate() {
    let mut m = Model::new(1)
        .with("libobs.show_scene_item.legacy-child", 1)
        .with("libobs.hide_scene_item.legacy-child", 2)
        .with("libobs.show_scene_item.1", 3);
    m.run(Some("legacy-child"));
    let pair = m.registered();
    assert_eq!(pair.show_binding, Some(1));
    assert_eq!(pair.hide_binding, Some(2));
    // The legacy keys stay.
    assert_eq!(
        m.data.get(&b("libobs.show_scene_item.legacy-child")),
        Some(&1)
    );
    assert!(m.held.is_empty());

    let mut m = Model::new(2).with("libobs.hide_scene_item.legacy-other", 4);
    m.run(Some("legacy-other"));
    let pair = m.registered();
    assert_eq!(pair.show_binding, None);
    assert_eq!(pair.hide_binding, Some(4));
    assert!(
        !m.log
            .iter()
            .any(|c| matches!(c, SetArray(k, _) if k == &b("libobs.show_scene_item.2")))
    );

    // An id-based binding with no legacy one is loaded as it is.
    let mut m = Model::new(2).with("libobs.show_scene_item.2", 8);
    m.run(Some("y"));
    assert_eq!(m.registered().show_binding, Some(8));
    assert!(!m.log.iter().any(|c| matches!(c, SetArray(..))));
}

fn name_strategy() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop::option::weighted(
        0.9,
        prop::collection::vec(
            prop_oneof![Just(b'%'), Just(b'1'), Just(b'a'), Just(b'.'), 1u8..=255],
            0..8,
        ),
    )
}

fn template_strategy() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop::option::weighted(
        0.9,
        prop::collection::vec(prop_oneof![Just(b'%'), Just(b'1'), Just(b'x')], 0..8),
    )
}

/// Every `%1` of `template` replaced by `name`, scanning left to right.
fn replaced(template: &[u8], name: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < template.len() {
        if template[i..].starts_with(b"%1") {
            out.extend_from_slice(name);
            i += 2;
        } else {
            out.push(template[i]);
            i += 1;
        }
    }
    out
}

proptest! {
    #[test]
    fn names_descriptions_and_migration(
        id in any::<i64>(),
        name in name_strategy(),
        show_t in template_strategy(),
        hide_t in template_strategy(),
        legacy_show in any::<bool>(),
        legacy_hide in any::<bool>(),
        id_show in any::<bool>(),
    ) {
        let mut m = Model::new(id);
        m.show_template = show_t.clone();
        m.hide_template = hide_t.clone();
        let printed = name.clone().unwrap_or_else(|| b"(null)".to_vec());
        let legacy = |side: &str| {
            let mut key = format!("libobs.{side}_scene_item.").into_bytes();
            key.extend_from_slice(&printed);
            key
        };
        let (ls, lh) = (legacy("show"), legacy("hide"));
        if legacy_show { m.data.insert(ls.clone(), 1); }
        if legacy_hide { m.data.insert(lh.clone(), 2); }
        let show = format!("libobs.show_scene_item.{id}").into_bytes();
        let hide = format!("libobs.hide_scene_item.{id}").into_bytes();
        // A legacy key can equal an id key (a source named like an id).
        if id_show && !m.data.contains_key(&show) { m.data.insert(show.clone(), 3); }
        let before = m.data.clone();

        init_hotkeys(&mut m, name.as_deref());

        let name = name.unwrap_or_default();
        let desc = |t: &Option<Vec<u8>>| t.as_ref().filter(|t| !t.is_empty()).map(|t| replaced(t, &name));
        let pair = m.registered().clone();
        prop_assert_eq!(&pair.show, &show);
        prop_assert_eq!(&pair.hide, &hide);
        prop_assert_eq!(pair.show_desc, desc(&show_t));
        prop_assert_eq!(pair.hide_desc, desc(&hide_t));

        // The show migration runs first, so the hide one reads what it left.
        let mut expect = before.clone();
        if let Some(&a) = expect.get(&ls) { expect.insert(show.clone(), a); }
        if let Some(&a) = expect.get(&lh) { expect.insert(hide.clone(), a); }
        prop_assert_eq!(&m.data, &expect);
        prop_assert_eq!(pair.show_binding, expect.get(&show).copied());
        prop_assert_eq!(pair.hide_binding, expect.get(&hide).copied());
        prop_assert!(m.held.is_empty());
        prop_assert_eq!(m.pair, Some(41));
        prop_assert_eq!(m.log.last(), Some(&SetPair(41)));
    }
}
