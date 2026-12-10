//! Tier 1 of `get_mix_for_video()` (#6416) over a recording host: the mix
//! list, its mutex and each mix's video output. The lock brackets every
//! read and is released on every path, the count is read once, the walk
//! runs in list order and stops at the first mix whose video matches, and
//! no match answers none after every mix was read.
use obs_core::get_mix_for_video::{MixList, mix_for_video};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Lock,
    Unlock,
    Count,
    At(usize),
    Video(usize),
}

#[derive(Default)]
struct Host {
    /// Each listed mix's video, in list order (`None` is a NULL video).
    videos: Vec<Option<u8>>,
    locked: bool,
    events: Vec<Event>,
}

impl Host {
    fn new(videos: &[Option<u8>]) -> Self {
        Host {
            videos: videos.to_vec(),
            ..Host::default()
        }
    }

    /// Looks `video` up once; the lock must be free again and taken once.
    fn ask(&mut self, video: Option<u8>) -> Option<usize> {
        self.events.clear();
        let answer = mix_for_video(self, &video);
        assert!(!self.locked, "mixes_mutex left held");
        assert_eq!(self.events.first(), Some(&Event::Lock));
        assert_eq!(self.events.last(), Some(&Event::Unlock));
        assert_eq!(
            self.events
                .iter()
                .filter(|e| matches!(e, Event::Lock | Event::Unlock))
                .count(),
            2
        );
        assert_eq!(
            self.events.iter().filter(|e| **e == Event::Count).count(),
            1,
            "count read once"
        );
        answer
    }

    /// The events a walk that reads mixes `0..read` makes.
    fn walk(read: usize) -> Vec<Event> {
        let mut events = vec![Event::Lock, Event::Count];
        for index in 0..read {
            events.push(Event::At(index));
            events.push(Event::Video(index));
        }
        events.push(Event::Unlock);
        events
    }
}

impl MixList for Host {
    type Mix = usize;
    type Video = Option<u8>;
    fn lock(&mut self) {
        assert!(!self.locked, "recursive lock");
        self.locked = true;
        self.events.push(Event::Lock);
    }
    fn unlock(&mut self) {
        assert!(self.locked, "unlock without lock");
        self.locked = false;
        self.events.push(Event::Unlock);
    }
    fn count(&mut self) -> usize {
        assert!(self.locked, "count read outside the lock");
        self.events.push(Event::Count);
        self.videos.len()
    }
    fn at(&mut self, index: usize) -> usize {
        assert!(self.locked, "list read outside the lock");
        assert!(index < self.videos.len(), "read past the list");
        self.events.push(Event::At(index));
        index
    }
    fn video(&mut self, mix: &usize) -> Option<u8> {
        assert!(self.locked, "video read outside the lock");
        self.events.push(Event::Video(*mix));
        self.videos[*mix]
    }
}

#[test]
fn no_mixes_is_none() {
    let mut host = Host::new(&[]);
    assert_eq!(host.ask(Some(1)), None);
    assert_eq!(host.events, Host::walk(0));
    assert_eq!(host.ask(None), None);
    assert_eq!(host.events, Host::walk(0));
}

#[test]
fn the_matching_mix_is_found_and_the_walk_stops() {
    let mut host = Host::new(&[Some(1), Some(2), Some(3)]);
    assert_eq!(host.ask(Some(1)), Some(0));
    assert_eq!(host.events, Host::walk(1));
    assert_eq!(host.ask(Some(2)), Some(1));
    assert_eq!(host.events, Host::walk(2));
    assert_eq!(host.ask(Some(3)), Some(2));
    assert_eq!(host.events, Host::walk(3));
}

#[test]
fn the_first_of_two_matches_wins() {
    let mut host = Host::new(&[Some(4), Some(7), Some(7)]);
    assert_eq!(host.ask(Some(7)), Some(1));
    assert_eq!(host.events, Host::walk(2));
}

#[test]
fn no_match_reads_every_mix_and_is_none() {
    let mut host = Host::new(&[Some(1), None, Some(3)]);
    assert_eq!(host.ask(Some(9)), None);
    assert_eq!(host.events, Host::walk(3));
}

#[test]
fn a_null_video_matches_only_a_mix_without_video() {
    let mut host = Host::new(&[Some(1), Some(2)]);
    assert_eq!(host.ask(None), None);
    assert_eq!(host.events, Host::walk(2));
    let mut host = Host::new(&[Some(1), None, None]);
    assert_eq!(host.ask(None), Some(1));
    assert_eq!(host.events, Host::walk(2));
}

#[test]
fn asking_again_answers_the_same() {
    let mut host = Host::new(&[Some(5), Some(6)]);
    for _ in 0..8 {
        assert_eq!(host.ask(Some(6)), Some(1));
        assert_eq!(host.ask(Some(8)), None);
    }
    assert_eq!(host.videos, [Some(5), Some(6)]);
}
