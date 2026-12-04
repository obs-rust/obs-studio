//! Tier 1: `get_new_filter_name()` and `filter_compatible()` over a
//! recording model of the lookups, releases, name reads and the
//! allocation, without FFI or unsafe code.
use obs_source::filter_name::{NewName, OutputFlags, filter_compatible, new_filter_name};
use obs_source::source_filter_chain::{ASYNC, AUDIO, VIDEO, compatible};
use std::cell::RefCell;
use std::ffi::{CStr, CString};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    /// The caller's name read.
    Name,
    /// A lookup of this candidate (`None` for NULL).
    Lookup(Option<Vec<u8>>),
    /// The filter of this lookup (counted from 0) released.
    Release(usize),
    /// The returned name allocated.
    Alloc(Vec<u8>),
}

/// A filter the lookup returned; not `Copy`, so each is released once.
#[derive(Debug)]
struct Hit(usize);

/// A model of libobs: the caller's name, the names the destination's
/// filters have (`None` stands for a filter found by a NULL name), a name
/// change made by the n-th lookup, and every call in order.
struct Model {
    name: Option<Vec<u8>>,
    taken: Vec<Option<Vec<u8>>>,
    rename: Option<(usize, Option<Vec<u8>>)>,
    lookups: usize,
    events: Vec<Event>,
    outstanding: usize,
}

impl Model {
    fn new(name: Option<&str>, taken: &[&str]) -> Self {
        Self {
            name: name.map(|name| name.as_bytes().to_vec()),
            taken: taken.iter().map(|t| Some(t.as_bytes().to_vec())).collect(),
            rename: None,
            lookups: 0,
            events: Vec::new(),
            outstanding: 0,
        }
    }
}

impl NewName for Model {
    type Filter = Hit;
    type Name = Vec<u8>;
    fn name(&mut self) -> Option<CString> {
        self.events.push(Event::Name);
        self.name
            .clone()
            .map(|name| CString::new(name).expect("model names have no NUL"))
    }
    fn lookup(&mut self, candidate: Option<&CStr>) -> Option<Hit> {
        let candidate = candidate.map(|c| c.to_bytes().to_vec());
        self.events.push(Event::Lookup(candidate.clone()));
        let index = self.lookups;
        self.lookups += 1;
        if let Some((at, name)) = &self.rename
            && *at == index
        {
            self.name = name.clone();
        }
        if self.taken.contains(&candidate) {
            self.outstanding += 1;
            Some(Hit(index))
        } else {
            None
        }
    }
    fn release(&mut self, filter: Hit) {
        self.outstanding -= 1;
        self.events.push(Event::Release(filter.0));
    }
    fn alloc(&mut self, name: &CStr) -> Vec<u8> {
        self.events.push(Event::Alloc(name.to_bytes().to_vec()));
        name.to_bytes().to_vec()
    }
}

/// The name returned for `model`, checking every hit was released.
fn run(model: &mut Model) -> Option<String> {
    let out = new_filter_name(model);
    assert_eq!(model.outstanding, 0, "every filter found is released");
    out.map(|name| String::from_utf8(name).expect("utf-8"))
}

fn lookup(name: &str) -> Event {
    Event::Lookup(Some(name.as_bytes().to_vec()))
}

fn alloc(name: &str) -> Event {
    Event::Alloc(name.as_bytes().to_vec())
}

#[test]
fn a_free_name_is_kept() {
    let mut model = Model::new(Some("Color"), &[]);
    assert_eq!(run(&mut model).as_deref(), Some("Color"));
    assert_eq!(model.events, [Event::Name, lookup("Color"), alloc("Color")]);
}

#[test]
fn a_taken_name_gets_2() {
    let mut model = Model::new(Some("Color"), &["Color"]);
    assert_eq!(run(&mut model).as_deref(), Some("Color 2"));
    assert_eq!(
        model.events,
        [
            Event::Name,
            lookup("Color"),
            Event::Release(0),
            Event::Name,
            lookup("Color 2"),
            alloc("Color 2"),
        ]
    );
}

#[test]
fn several_taken_names_count_up() {
    let mut model = Model::new(Some("Color"), &["Color 3", "Color", "Color 2"]);
    assert_eq!(run(&mut model).as_deref(), Some("Color 4"));
    let lookups: Vec<_> = model
        .events
        .iter()
        .filter(|e| matches!(e, Event::Lookup(_)))
        .cloned()
        .collect();
    assert_eq!(
        lookups,
        [
            lookup("Color"),
            lookup("Color 2"),
            lookup("Color 3"),
            lookup("Color 4")
        ]
    );
    assert_eq!(
        model
            .events
            .iter()
            .filter(|e| matches!(e, Event::Release(_)))
            .count(),
        3
    );
}

#[test]
fn a_gap_is_taken_first() {
    let mut model = Model::new(Some("Color"), &["Color", "Color 3"]);
    assert_eq!(run(&mut model).as_deref(), Some("Color 2"));
}

#[test]
fn the_number_follows_the_original_name() {
    let mut model = Model::new(Some("Color 2"), &["Color 2", "Color 2 2"]);
    assert_eq!(run(&mut model).as_deref(), Some("Color 2 3"));
}

#[test]
fn a_hundred_taken_names() {
    let mut taken = vec!["x".to_owned()];
    taken.extend((2..=100).map(|n| format!("x {n}")));
    let taken: Vec<&str> = taken.iter().map(String::as_str).collect();
    let mut model = Model::new(Some("x"), &taken);
    assert_eq!(run(&mut model).as_deref(), Some("x 101"));
    assert_eq!(model.lookups, 101);
}

#[test]
fn a_null_name_is_tried_as_null() {
    let mut model = Model::new(None, &[]);
    assert_eq!(run(&mut model), None);
    assert_eq!(model.events, [Event::Name, Event::Lookup(None)]);
}

#[test]
fn an_empty_name_is_tried_as_null() {
    let mut model = Model::new(Some(""), &[]);
    assert_eq!(run(&mut model), None);
    assert_eq!(model.events, [Event::Name, Event::Lookup(None)]);
}

#[test]
fn an_empty_name_found_by_null_prints_its_number() {
    let mut model = Model::new(Some(""), &[]);
    model.taken.push(None);
    assert_eq!(run(&mut model).as_deref(), Some(" 2"));
    assert_eq!(
        model.events,
        [
            Event::Name,
            Event::Lookup(None),
            Event::Release(0),
            Event::Name,
            lookup(" 2"),
            alloc(" 2"),
        ]
    );
}

#[test]
fn a_null_name_found_by_null_prints_null() {
    let mut model = Model::new(None, &["(null) 2"]);
    model.taken.push(None);
    assert_eq!(run(&mut model).as_deref(), Some("(null) 3"));
}

#[test]
fn the_name_is_read_again_for_each_retry() {
    // The first lookup renames the caller's string: the C's dstr_printf
    // reads the new one.
    let mut model = Model::new(Some("a"), &["a"]);
    model.rename = Some((0, Some(b"b".to_vec())));
    assert_eq!(run(&mut model).as_deref(), Some("b 2"));
    // A second rename, to NULL, after the second lookup.
    let mut model = Model::new(Some("a"), &["a", "b 2"]);
    model.rename = Some((0, Some(b"b".to_vec())));
    let out = new_filter_name(&mut Renames {
        inner: &mut model,
        then: Some((1, None)),
    });
    assert_eq!(out.as_deref(), Some(&b"(null) 3"[..]));
    assert_eq!(model.outstanding, 0);
}

/// A second rename on top of the model's first.
struct Renames<'a> {
    inner: &'a mut Model,
    then: Option<(usize, Option<Vec<u8>>)>,
}

impl NewName for Renames<'_> {
    type Filter = Hit;
    type Name = Vec<u8>;
    fn name(&mut self) -> Option<CString> {
        self.inner.name()
    }
    fn lookup(&mut self, candidate: Option<&CStr>) -> Option<Hit> {
        let index = self.inner.lookups;
        let hit = self.inner.lookup(candidate);
        if let Some((at, name)) = &self.then
            && *at == index
        {
            self.inner.name = name.clone();
        }
        hit
    }
    fn release(&mut self, filter: Hit) {
        self.inner.release(filter);
    }
    fn alloc(&mut self, name: &CStr) -> Vec<u8> {
        self.inner.alloc(name)
    }
}

#[test]
fn bytes_that_are_not_utf8_are_kept() {
    let mut model = Model::new(None, &[]);
    model.name = Some(vec![0xff, b'a']);
    model.taken.push(Some(vec![0xff, b'a']));
    let out = new_filter_name(&mut model);
    assert_eq!(out.as_deref(), Some(&[0xff, b'a', b' ', b'2'][..]));
}

#[test]
fn only_the_last_name_is_allocated() {
    let mut model = Model::new(Some("f"), &["f", "f 2", "f 3"]);
    run(&mut model);
    let allocs: Vec<_> = model
        .events
        .iter()
        .filter(|e| matches!(e, Event::Alloc(_)))
        .cloned()
        .collect();
    assert_eq!(allocs, [alloc("f 4")]);
    assert_eq!(model.events.last(), Some(&alloc("f 4")));
}

// ---------------------------------------------------------------------------
// filter_compatible()

/// Two sources' flags, and every read in order.
struct Flags {
    flags: [u32; 2],
    reads: RefCell<Vec<usize>>,
}

impl OutputFlags for Flags {
    type Source = usize;
    fn output_flags(&self, source: usize) -> u32 {
        self.reads.borrow_mut().push(source);
        self.flags[source]
    }
}

#[test]
fn compatible_is_the_filter_chain_rule() {
    let bits = [0, VIDEO, AUDIO, ASYNC, 0x10, 0x8000_0000];
    let mut sets = Vec::new();
    for mask in 0..(1u32 << bits.len()) {
        sets.push(
            bits.iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .fold(0, |acc, (_, b)| acc | b),
        );
    }
    for &source in &sets {
        for &filter in &sets {
            let host = Flags {
                flags: [source, filter],
                reads: RefCell::new(Vec::new()),
            };
            assert_eq!(
                filter_compatible(&host, 0, 1),
                compatible(source, filter),
                "{source:#x} {filter:#x}"
            );
            assert_eq!(*host.reads.borrow(), [0, 1]);
        }
    }
}

#[test]
fn an_audio_filter_does_not_go_on_a_video_source() {
    let host = Flags {
        flags: [VIDEO, AUDIO],
        reads: RefCell::new(Vec::new()),
    };
    assert!(!filter_compatible(&host, 0, 1));
    let host = Flags {
        flags: [VIDEO | AUDIO, AUDIO],
        reads: RefCell::new(Vec::new()),
    };
    assert!(filter_compatible(&host, 0, 1));
    // An async video source takes a plain video filter.
    let host = Flags {
        flags: [VIDEO | ASYNC, VIDEO],
        reads: RefCell::new(Vec::new()),
    };
    assert!(filter_compatible(&host, 0, 1));
}
