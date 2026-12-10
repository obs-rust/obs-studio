//! Tier 1 for `obs_load_effect()` (#6414): a full slot asks nothing; an
//! empty one finds, creates from the found name, stores, then frees the
//! name, and the result is the slot read again.
use obs_core::load_effect::{EffectLoader, load_effect};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Slot(Option<u32>),
    Find,
    Create(Option<&'static str>),
    Store(Option<u32>),
    Free(Option<&'static str>),
}

/// A recording host: the slot, what find answers and what create answers.
struct Host {
    slot: Option<u32>,
    found: Option<&'static str>,
    created: Option<u32>,
    calls: Vec<Call>,
}

impl Host {
    fn new(slot: Option<u32>, found: Option<&'static str>, created: Option<u32>) -> Self {
        Self {
            slot,
            found,
            created,
            calls: Vec::new(),
        }
    }
}

impl EffectLoader for Host {
    type Name = Option<&'static str>;
    type Effect = u32;
    fn slot(&mut self) -> Option<u32> {
        self.calls.push(Call::Slot(self.slot));
        self.slot
    }
    fn find(&mut self) -> Option<&'static str> {
        self.calls.push(Call::Find);
        self.found
    }
    fn create(&mut self, name: &Option<&'static str>) -> Option<u32> {
        self.calls.push(Call::Create(*name));
        self.created
    }
    fn store(&mut self, effect: Option<u32>) {
        self.calls.push(Call::Store(effect));
        self.slot = effect;
    }
    fn free(&mut self, name: Option<&'static str>) {
        self.calls.push(Call::Free(name));
    }
}

#[test]
fn a_full_slot_asks_nothing() {
    for (found, created) in [(None, None), (Some("x.effect"), Some(9))] {
        let mut host = Host::new(Some(7), found, created);
        assert_eq!(load_effect(&mut host), Some(7));
        assert_eq!(host.slot, Some(7));
        assert_eq!(host.calls, [Call::Slot(Some(7)), Call::Slot(Some(7))]);
    }
}

#[test]
fn an_empty_slot_is_filled_then_the_name_freed() {
    let mut host = Host::new(None, Some("/data/libobs/deinterlace_yadif.effect"), Some(3));
    assert_eq!(load_effect(&mut host), Some(3));
    assert_eq!(host.slot, Some(3));
    let name = Some("/data/libobs/deinterlace_yadif.effect");
    assert_eq!(
        host.calls,
        [
            Call::Slot(None),
            Call::Find,
            Call::Create(name),
            Call::Store(Some(3)),
            Call::Free(name),
            Call::Slot(Some(3)),
        ]
    );
}

#[test]
fn a_missing_file_still_creates_from_null_and_frees_it() {
    let mut host = Host::new(None, None, None);
    assert_eq!(load_effect(&mut host), None);
    assert_eq!(
        host.calls,
        [
            Call::Slot(None),
            Call::Find,
            Call::Create(None),
            Call::Store(None),
            Call::Free(None),
            Call::Slot(None),
        ]
    );
}

#[test]
fn a_failed_create_leaves_the_slot_empty_and_is_asked_again() {
    let mut host = Host::new(None, Some("bad.effect"), None);
    assert_eq!(load_effect(&mut host), None);
    assert_eq!(host.slot, None);
    host.calls.clear();
    host.created = Some(5);
    assert_eq!(load_effect(&mut host), Some(5));
    assert_eq!(
        host.calls,
        [
            Call::Slot(None),
            Call::Find,
            Call::Create(Some("bad.effect")),
            Call::Store(Some(5)),
            Call::Free(Some("bad.effect")),
            Call::Slot(Some(5)),
        ]
    );
    host.calls.clear();
    assert_eq!(load_effect(&mut host), Some(5));
    assert_eq!(host.calls, [Call::Slot(Some(5)), Call::Slot(Some(5))]);
}
