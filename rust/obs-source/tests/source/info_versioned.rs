//! Tier 1: the versioned source type lookup and the type enable switch over
//! model registries. The lookup cases follow
//! test/cmocka/test_source_info_versioned.c, as the duplicate check of
//! `obs_register_source_s()` sees them, then the read order and the NULL IDs.
use obs_source::info_versioned::{CAP_DISABLED, TypeFlags, VersionedRegistry, find, set_enabled};

/// A registry of (unversioned ID, version) entries (`None` is a NULL ID)
/// that logs every read.
struct Model {
    entries: Vec<(Option<Vec<u8>>, u32)>,
    reads: Vec<Read>,
}

#[derive(Debug, PartialEq)]
enum Read {
    Count,
    Id(usize),
    Version(usize),
}

impl Model {
    fn new(entries: &[(Option<&str>, u32)]) -> Self {
        Self {
            entries: entries
                .iter()
                .map(|(id, version)| (id.map(|id| id.as_bytes().to_vec()), *version))
                .collect(),
            reads: Vec::new(),
        }
    }
}

impl VersionedRegistry for Model {
    fn count(&mut self) -> usize {
        self.reads.push(Read::Count);
        self.entries.len()
    }

    fn unversioned_id(&mut self, index: usize) -> Option<&[u8]> {
        self.reads.push(Read::Id(index));
        self.entries[index].0.as_deref()
    }

    fn version(&mut self, index: usize) -> u32 {
        self.reads.push(Read::Version(index));
        self.entries[index].1
    }
}

/// An asked ID, read when the lookup compares it.
fn asked<'a>(id: &'a [u8]) -> Option<impl FnOnce() -> &'a [u8]> {
    Some(move || id)
}

/// A NULL asked ID.
const NULL: Option<fn() -> &'static [u8]> = None;

fn lookup(entries: &[(Option<&str>, u32)], id: &str, version: u32) -> Option<usize> {
    find(&mut Model::new(entries), asked(id.as_bytes()), version)
}

/// The registry `obs_register_source_s()` builds from `registrations`: each
/// one is kept only when the lookup finds no entry with its unversioned ID
/// and version. Returns which were refused.
fn register(registrations: &[(&str, u32)]) -> Vec<bool> {
    let mut model = Model::new(&[]);
    registrations
        .iter()
        .map(|&(id, version)| {
            let refused = find(&mut model, asked(id.as_bytes()), version).is_some();
            if !refused {
                model.entries.push((Some(id.as_bytes().to_vec()), version));
            }
            refused
        })
        .collect()
}

#[test]
fn same_id_and_version_is_refused() {
    assert_eq!(
        register(&[
            ("info2_dup", 0),
            ("info2_dup", 0),
            ("info2_dup_v2", 2),
            ("info2_dup_v2", 2),
        ]),
        [false, true, false, true]
    );
}

#[test]
fn other_version_is_kept() {
    assert_eq!(
        register(&[
            ("info2_ver", 0),
            ("info2_ver", 1),
            ("info2_rev", 3),
            ("info2_rev", 0),
            ("info2_ver", 1),
            ("info2_rev", 3),
            ("info2_rev", 0),
        ]),
        [false, false, false, false, true, true, true]
    );
}

/// The unversioned ID is compared, whole and bytewise: "info2_x" at version
/// 1 (stored as "info2_x_v1") does not refuse an unversioned "info2_x_v1".
#[test]
fn unversioned_id_is_compared() {
    assert_eq!(
        register(&[
            ("info2_x", 1),
            ("info2_x_v1", 1),
            ("info2_x_v1", 0),
            ("INFO2_X", 1),
            ("info2_", 1),
            ("info2_xx", 1),
            ("info2_x", 1),
        ]),
        [false, false, false, false, false, false, true]
    );
}

#[test]
fn first_match_wins_and_versions_are_whole() {
    let entries = [
        (Some("a"), 1),
        (Some("a"), 0),
        (Some("a"), 0),
        (Some(""), u32::MAX),
    ];
    assert_eq!(lookup(&entries, "a", 0), Some(1));
    assert_eq!(lookup(&entries, "a", 1), Some(0));
    assert_eq!(lookup(&entries, "a", 2), None);
    assert_eq!(lookup(&entries, "a", u32::MAX), None);
    assert_eq!(lookup(&entries, "", u32::MAX), Some(3));
    assert_eq!(lookup(&entries, "", 0), None);
    assert_eq!(lookup(&[], "a", 0), None);
    // Bytes, not characters: no folding, no normalization.
    let mut model = Model {
        entries: vec![(Some(b"\xc3\xa9".to_vec()), 0), (Some(b"\xff".to_vec()), 0)],
        reads: Vec::new(),
    };
    assert_eq!(find(&mut model, asked(b"\xff"), 0), Some(1));
    assert_eq!(find(&mut model, asked("é".as_bytes()), 0), Some(0));
    assert_eq!(find(&mut model, asked(b"e\xcc\x81"), 0), None);
}

#[test]
fn reads_follow_the_c_loop() {
    // The count before every entry and once more at the end; the version
    // only of an entry whose ID matched.
    let mut model = Model::new(&[(Some("a"), 0), (Some("b"), 1), (Some("b"), 2)]);
    assert_eq!(find(&mut model, asked(b"b"), 3), None);
    assert_eq!(
        model.reads,
        [
            Read::Count,
            Read::Id(0),
            Read::Count,
            Read::Id(1),
            Read::Version(1),
            Read::Count,
            Read::Id(2),
            Read::Version(2),
            Read::Count,
        ]
    );
    // A match stops the walk.
    let mut model = Model::new(&[(Some("a"), 0), (Some("a"), 1), (Some("a"), 1)]);
    assert_eq!(find(&mut model, asked(b"a"), 1), Some(1));
    assert_eq!(
        model.reads,
        [
            Read::Count,
            Read::Id(0),
            Read::Version(0),
            Read::Count,
            Read::Id(1),
            Read::Version(1),
        ]
    );
}

/// As in the C loop, the asked ID is read once, at the first comparison: with
/// nothing registered it is never read.
#[test]
fn asked_id_is_read_only_to_compare() {
    let mut model = Model::new(&[]);
    let unread = Some(|| -> &[u8] { panic!("the asked ID was read with nothing registered") });
    assert_eq!(find(&mut model, unread, 0), None);
    let mut reads = 0;
    let mut model = Model::new(&[(Some("a"), 0), (Some("b"), 0), (Some("b"), 7)]);
    let counted = Some(|| {
        reads += 1;
        &b"b"[..]
    });
    assert_eq!(find(&mut model, counted, 7), Some(2));
    assert_eq!(reads, 1);
}

/// Intentional difference: the C crashes in strcmp on a NULL ID once any type
/// is registered; the port finds nothing and reads nothing.
#[test]
fn null_id_finds_nothing() {
    for entries in [
        &[][..],
        &[(Some("a"), 0)][..],
        &[(None, 0), (Some(""), 0)][..],
    ] {
        let mut model = Model::new(entries);
        assert_eq!(find(&mut model, NULL, 0), None);
        assert!(model.reads.is_empty());
    }
}

/// Intentional difference: a registered NULL unversioned ID matches nothing
/// and its version is not read, where the C would pass it to strcmp.
#[test]
fn null_registered_id_matches_nothing() {
    let mut model = Model::new(&[(None, 0), (Some("a"), 0)]);
    assert_eq!(find(&mut model, asked(b"a"), 0), Some(1));
    assert!(!model.reads.contains(&Read::Version(0)));
    assert_eq!(lookup(&[(None, 0)], "", 0), None);
}

/// One type's flags, logging every read and store.
struct Flags {
    flags: u32,
    log: Vec<FlagAccess>,
}

#[derive(Debug, PartialEq)]
enum FlagAccess {
    Read,
    Store(u32),
}

impl TypeFlags for Flags {
    fn output_flags(&mut self) -> u32 {
        self.log.push(FlagAccess::Read);
        self.flags
    }

    fn set_output_flags(&mut self, flags: u32) {
        self.log.push(FlagAccess::Store(flags));
        self.flags = flags;
    }
}

fn toggled(flags: u32, enable: bool) -> Flags {
    let mut info = Flags {
        flags,
        log: Vec::new(),
    };
    set_enabled(&mut info, enable);
    info
}

/// The cases of `enable_source_type_toggles_disabled`: set, set again,
/// clear, clear again, and a type registered disabled.
#[test]
fn enable_source_type_toggles_disabled() {
    const AUDIO: u32 = 1 << 1;
    const DO_NOT_DUPLICATE: u32 = 1 << 7;
    let flags = AUDIO | DO_NOT_DUPLICATE;
    assert_eq!(CAP_DISABLED, 1 << 10);
    assert_eq!(toggled(flags, false).flags, flags | CAP_DISABLED);
    assert_eq!(
        toggled(flags | CAP_DISABLED, false).flags,
        flags | CAP_DISABLED
    );
    assert_eq!(toggled(flags | CAP_DISABLED, true).flags, flags);
    assert_eq!(toggled(flags, true).flags, flags);
}

/// Every other bit is kept, and the flags are read once and stored once,
/// whatever they held.
#[test]
fn only_the_disabled_bit_changes() {
    for flags in [
        0,
        CAP_DISABLED,
        !CAP_DISABLED,
        u32::MAX,
        0x5555_5555,
        0xaaaa_aaaa,
    ] {
        let on = toggled(flags, true);
        assert_eq!(on.flags, flags & !CAP_DISABLED);
        assert_eq!(on.log, [FlagAccess::Read, FlagAccess::Store(on.flags)]);
        let off = toggled(flags, false);
        assert_eq!(off.flags, flags | CAP_DISABLED);
        assert_eq!(off.log, [FlagAccess::Read, FlagAccess::Store(off.flags)]);
    }
}
