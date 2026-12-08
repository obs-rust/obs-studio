//! Safe Tier 1 mirror of test_hotkey_pair_register_frontend.c. The backend
//! models only the unchanged pair engine (register_hotkey_pair_internal) and
//! the frontend fields adapter; Tier 2 runs the same assertions against the
//! real engine.
use obs_hotkey::pair_register::{INVALID_PAIR_ID, Kind, Registry, register_frontend};
use std::collections::BTreeMap;

/// The frontend's registerer: NULL.
const NULL: usize = 0;
/// Callback tags: the first and second half's distinct active functions.
const FIRST: usize = 1;
const SECOND: usize = 2;
/// The frontend fields adapter's identity weak helper.
const IDENTITY: usize = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    names: [String; 2],
    descriptions: [String; 2],
    callbacks: [Option<usize>; 2],
    data: [Option<usize>; 2],
}

fn request(names: [&str; 4], data: [Option<usize>; 2]) -> Request {
    Request {
        names: [names[0].into(), names[2].into()],
        descriptions: [names[1].into(), names[3].into()],
        callbacks: [Some(FIRST), Some(SECOND)],
        data,
    }
}

/// The fields adapter's result: the weak helper and the context.
type Fields = (usize, usize);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Fields(Kind, usize),
    Register(Kind, usize, Fields, Request),
}

#[derive(Debug)]
struct Key {
    name: String,
    description: String,
    kind: Kind,
    registerer: usize,
    context: usize,
    partner: usize,
    pair: usize,
    half: usize,
}

#[derive(Default, Clone, Copy, Debug)]
struct Calls {
    calls: usize,
    callback: usize,
    pair: usize,
    key: usize,
    pressed: bool,
}

#[derive(Default)]
struct Engine {
    available: bool,
    next_pair: usize,
    next_key: usize,
    events: Vec<Event>,
    keys: BTreeMap<usize, Key>,
    pairs: BTreeMap<usize, Request>,
    calls: BTreeMap<usize, Calls>,
    rerouting: bool,
}

impl Engine {
    fn live() -> Self {
        Self {
            available: true,
            ..Self::default()
        }
    }

    fn inventory(&self) -> Vec<usize> {
        self.keys.keys().copied().collect()
    }

    /// obs_hotkey_trigger_routed_callback: only while rerouting is enabled.
    fn trigger(&mut self, id: usize, pressed: bool) {
        if !self.rerouting {
            return;
        }
        let key = &self.keys[&id];
        let pair = &self.pairs[&key.pair];
        let callback = pair.callbacks[key.half].unwrap();
        let data = pair.data[key.half].unwrap();
        let call = self.calls.entry(data).or_default();
        call.calls += 1;
        call.callback = callback;
        call.pair = key.pair;
        call.key = id;
        call.pressed = pressed;
    }

    /// obs_hotkey_pair_save: the frontend pair has no saved bindings yet.
    fn save(&self, pair: usize) -> [usize; 2] {
        assert!(self.pairs.contains_key(&pair));
        [0, 0]
    }

    fn unregister_pair(&mut self, pair: usize) {
        if self.pairs.remove(&pair).is_some() {
            self.keys.retain(|_, key| key.pair != pair);
        }
    }
}

impl Registry<Request> for Engine {
    type Owner = usize;
    type Fields = Fields;

    fn fields(&mut self, kind: Kind, owner: usize) -> Fields {
        assert_eq!(kind, Kind::Frontend);
        assert_eq!(owner, NULL);
        self.events.push(Event::Fields(kind, owner));
        (IDENTITY, NULL)
    }

    fn register(&mut self, kind: Kind, owner: usize, fields: Fields, request: Request) -> usize {
        self.events
            .push(Event::Register(kind, owner, fields, request.clone()));
        if !self.available {
            return INVALID_PAIR_ID;
        }
        let (helper, context) = fields;
        let pair = self.next_pair;
        self.next_pair += 1;
        let mut ids = [0; 2];
        for (half, slot) in ids.iter_mut().enumerate() {
            // Each half's registerer is the identity helper applied to NULL.
            assert_eq!(helper, IDENTITY);
            let id = self.next_key;
            self.next_key += 1;
            self.keys.insert(
                id,
                Key {
                    name: request.names[half].clone(),
                    description: request.descriptions[half].clone(),
                    kind,
                    registerer: owner,
                    context,
                    partner: usize::MAX,
                    pair,
                    half,
                },
            );
            *slot = id;
        }
        self.keys.get_mut(&ids[0]).unwrap().partner = ids[1];
        self.keys.get_mut(&ids[1]).unwrap().partner = ids[0];
        self.pairs.insert(pair, request);
        pair
    }
}

#[test]
fn test_hotkey_pair_register_frontend_unavailable_core() {
    let mut engine = Engine::default();
    let args = request(["first", "First", "second", "Second"], [None, None]);
    assert_eq!(
        register_frontend(&mut engine, NULL, args.clone()),
        INVALID_PAIR_ID
    );
    // The frontend fields are still read; the engine's failed lock refuses.
    assert_eq!(
        engine.events,
        [
            Event::Fields(Kind::Frontend, NULL),
            Event::Register(Kind::Frontend, NULL, (IDENTITY, NULL), args),
        ]
    );
    assert!(engine.keys.is_empty() && engine.pairs.is_empty());
}

// One half's routed callback, as in the C loop.
fn check_half(engine: &mut Engine, pair: usize, halves: [usize; 2], data: [usize; 2], i: usize) {
    engine.trigger(halves[i], true);
    let seen = engine.calls[&data[i]];
    assert_eq!(seen.calls, 1);
    assert_eq!(seen.callback, i + 1);
    assert_eq!(seen.pair, pair);
    assert_eq!(seen.key, halves[i]);
    assert!(seen.pressed);
    let other = engine.calls.get(&data[1 - i]).map_or(0, |c| c.calls);
    assert_eq!(other, if i == 0 { 0 } else { 2 });
    engine.trigger(halves[i], false);
    assert_eq!(engine.calls[&data[i]].calls, 2);
    assert!(!engine.calls[&data[i]].pressed);
}

#[test]
fn test_hotkey_pair_register_frontend_metadata_and_callbacks() {
    let mut engine = Engine::live();
    let (data0, data1) = (100, 101);
    let mut args = request(
        [
            "frontend.first",
            "First description",
            "frontend.second",
            "Second description",
        ],
        [Some(data0), Some(data1)],
    );
    let pair = register_frontend(&mut engine, NULL, args.clone());
    assert_ne!(pair, INVALID_PAIR_ID);
    assert_eq!(
        engine.events,
        [
            Event::Fields(Kind::Frontend, NULL),
            Event::Register(Kind::Frontend, NULL, (IDENTITY, NULL), args.clone()),
        ]
    );
    // Registration owns copies of all four strings.
    for text in args.names.iter_mut().chain(args.descriptions.iter_mut()) {
        *text = "x".repeat(text.len());
    }
    let keys = engine.inventory();
    assert_eq!(keys.len(), 2);
    let find = |name: &str| {
        keys.iter()
            .copied()
            .find(|id| engine.keys[id].name == name)
            .unwrap()
    };
    let halves = [find("frontend.first"), find("frontend.second")];
    for id in &keys {
        assert_eq!(engine.keys[id].kind, Kind::Frontend);
        assert_eq!(engine.keys[id].registerer, NULL);
        assert_eq!(engine.keys[id].context, NULL);
    }
    assert_eq!(engine.keys[&halves[0]].description, "First description");
    assert_eq!(engine.keys[&halves[1]].description, "Second description");
    assert_eq!(halves[1], halves[0] + 1);
    assert_eq!(engine.keys[&halves[0]].partner, halves[1]);
    assert_eq!(engine.keys[&halves[1]].partner, halves[0]);
    engine.rerouting = true;
    for half in 0..2 {
        check_half(&mut engine, pair, halves, [data0, data1], half);
    }
    engine.rerouting = false;
    assert_eq!(engine.save(pair), [0, 0]);
    engine.unregister_pair(pair);
    assert!(engine.inventory().is_empty());
}

#[test]
fn test_hotkey_pair_register_frontend_repeated_and_empty_names() {
    let mut engine = Engine::live();
    let args = request(["", "", "", ""], [Some(1), Some(2)]);
    let a = register_frontend(&mut engine, NULL, args.clone());
    let b = register_frontend(&mut engine, NULL, args);
    assert_ne!(a, INVALID_PAIR_ID);
    assert_eq!(b, a + 1);
    // Identical and empty names are legal, characterized, not endorsed.
    assert_eq!(engine.inventory().len(), 4);
    for key in engine.keys.values() {
        assert_eq!(key.name, "");
        assert_eq!(key.description, "");
    }
    engine.unregister_pair(a);
    assert_eq!(engine.inventory().len(), 2);
    engine.unregister_pair(b);
    assert!(engine.inventory().is_empty());
}

#[test]
fn engine_result_is_returned_unchanged() {
    let mut engine = Engine::live();
    engine.next_pair = usize::MAX - 1;
    let args = request(["a", "A", "b", "B"], [None, None]);
    assert_eq!(register_frontend(&mut engine, NULL, args), usize::MAX - 1);
    // NULL callbacks and data are forwarded unchanged.
    let mut engine = Engine::live();
    let args = Request {
        callbacks: [None, None],
        ..request(["a", "A", "b", "B"], [None, None])
    };
    let pair = register_frontend(&mut engine, NULL, args.clone());
    assert_eq!(engine.pairs[&pair], args);
}
