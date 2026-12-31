//! Tier 1: `obs_core::source_audio_list` on numbered sources: the front and
//! the removal from every place. [`List`] is also the list of the models in
//! `source_init_finalize` and `source_destroy`. What the steps write in the C
//! structs, under which mutex, is compared with the original C in
//! `source_init_finalize_parity` and `source_destroy_parity`.
use obs_core::source_audio_list::{Links, link_front, unlink};
use proptest::prelude::*;

/// Where a `prev_next_audio_source` points: the list head
/// (`&obs->data.first_audio_source`) or a source's `next_audio_source`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Head,
    NextOf(usize),
}

/// The core's audio source list over numbered sources.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub first: Option<usize>,
    pub next: Vec<Option<usize>>,
    pub prev_next: Vec<Option<Slot>>,
}

impl List {
    /// `count` sources, none of them on the list.
    pub fn with_sources(count: usize) -> Self {
        Self {
            first: None,
            next: vec![None; count],
            prev_next: vec![None; count],
        }
    }

    /// `count` sources, the first `linked` of them on the list in order (0
    /// heads it).
    pub fn linked(count: usize, linked: usize) -> Self {
        let mut list = Self::with_sources(count);
        for source in 0..linked {
            list.next[source] = (source + 1 < linked).then_some(source + 1);
            list.prev_next[source] = Some(if source == 0 {
                Slot::Head
            } else {
                Slot::NextOf(source - 1)
            });
        }
        list.first = (linked > 0).then_some(0);
        list
    }

    /// The sources from the head on, following `next_audio_source`.
    pub fn order(&self) -> Vec<usize> {
        let mut order = Vec::new();
        let mut at = self.first;
        while let Some(source) = at {
            order.push(source);
            at = self.next[source];
        }
        order
    }

    /// Each linked source's `prev_next_audio_source` points at the link that
    /// names it.
    pub fn assert_consistent(&self) {
        let mut link = Slot::Head;
        for source in self.order() {
            assert_eq!(self.prev_next[source], Some(link), "{self:?}");
            link = Slot::NextOf(source);
        }
    }
}

impl Links for List {
    type Source = usize;
    type Slot = Slot;
    fn head(&self) -> Slot {
        Slot::Head
    }
    fn next_slot(&self, source: usize) -> Slot {
        Slot::NextOf(source)
    }
    fn read(&self, slot: Slot) -> Option<usize> {
        match slot {
            Slot::Head => self.first,
            Slot::NextOf(source) => self.next[source],
        }
    }
    fn write(&mut self, slot: Slot, source: Option<usize>) {
        match slot {
            Slot::Head => self.first = source,
            Slot::NextOf(of) => self.next[of] = source,
        }
    }
    fn slot_of(&self, source: usize) -> Option<Slot> {
        self.prev_next[source]
    }
    fn set_slot_of(&mut self, source: usize, slot: Slot) {
        self.prev_next[source] = Some(slot);
    }
}

#[test]
fn sources_go_to_the_front() {
    let mut list = List::with_sources(4);
    link_front(&mut list, 2);
    assert_eq!(list.order(), [2]);
    link_front(&mut list, 0);
    link_front(&mut list, 3);
    assert_eq!(list.order(), [3, 0, 2]);
    list.assert_consistent();
    assert_eq!(list.prev_next[1], None);
}

#[test]
fn a_source_leaves_from_every_place() {
    for linked in 1..=4 {
        for me in 0..linked {
            let mut list = List::linked(linked, linked);
            unlink(&mut list, me);
            let want: Vec<_> = (0..linked).filter(|source| *source != me).collect();
            assert_eq!(list.order(), want, "{me} of {linked}");
            list.assert_consistent();
        }
    }
}

#[test]
fn a_source_off_the_list_leaves_it_alone() {
    let mut list = List::linked(3, 2);
    let before = list.clone();
    unlink(&mut list, 2);
    assert_eq!(list, before);
}

proptest! {
    /// Each source comes and goes once, as sources do, in any order.
    #[test]
    fn creations_and_destructions_keep_the_list(steps in prop::collection::vec(any::<(bool, usize)>(), 0..60)) {
        let mut list = List::with_sources(steps.len());
        let mut want: Vec<usize> = Vec::new();
        let mut created = 0;
        for (create, pick) in steps {
            if create || want.is_empty() {
                link_front(&mut list, created);
                want.insert(0, created);
                created += 1;
            } else {
                let source = want.remove(pick % want.len());
                unlink(&mut list, source);
            }
            prop_assert_eq!(list.order(), want.clone());
            list.assert_consistent();
        }
    }
}
