//! Tier 1: assertions from test/cmocka/test_canvas_scene_lookup.c over safe fixtures.
use obs_core::canvas_get_scene_by_name::{Host, get_scene_by_name};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Scene,
    Group,
    Input,
    SceneWithoutData,
}

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Lookup {
        canvas: Option<usize>,
        name: Option<String>,
        returned: Option<usize>,
    },
    FromSource {
        source: Option<usize>,
        returned: Option<usize>,
    },
    Release(Option<usize>),
}

struct Entry {
    canvas: usize,
    name: String,
    kind: Kind,
    scene_id: Option<usize>,
    in_table: bool,
    refs: usize,
}

struct Fixture {
    entries: Vec<Entry>,
    events: Vec<Event>,
}

impl Fixture {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            events: Vec::new(),
        }
    }

    fn add_entry(&mut self, canvas: usize, name: &str, kind: Kind) -> usize {
        let id = self.entries.len();
        let scene_id = matches!(kind, Kind::Scene).then_some(id + 100);
        self.entries.push(Entry {
            canvas,
            name: name.to_owned(),
            kind,
            scene_id,
            in_table: true,
            refs: 1,
        });
        id
    }

    fn remove_from_table(&mut self, id: usize) {
        self.entries[id].in_table = false;
    }

    fn release_owner(&mut self, id: usize) {
        assert!(self.entries[id].refs > 0, "over-released entry {id}");
        self.entries[id].refs -= 1;
    }

    fn expired(&self, id: usize) -> bool {
        self.entries[id].refs == 0
    }
}

impl Host for Fixture {
    type Canvas = Option<usize>;
    type Name = Option<&'static str>;
    type Source = usize;
    type Scene = usize;

    fn get_source_by_name(
        &mut self,
        canvas: Self::Canvas,
        name: Self::Name,
    ) -> Option<Self::Source> {
        let found = match (canvas, name) {
            (Some(canvas_id), Some(target)) => self
                .entries
                .iter_mut()
                .enumerate()
                .find(|(_, e)| {
                    e.in_table && e.canvas == canvas_id && e.name == target && e.refs > 0
                })
                .map(|(idx, e)| {
                    e.refs += 1;
                    idx
                }),
            _ => None,
        };
        self.events.push(Event::Lookup {
            canvas,
            name: name.map(str::to_owned),
            returned: found,
        });
        found
    }

    fn scene_from_source(&mut self, source: Option<Self::Source>) -> Option<Self::Scene> {
        let scene = source.and_then(|id| {
            let entry = &self.entries[id];
            (entry.kind == Kind::Scene)
                .then_some(entry.scene_id)
                .flatten()
        });
        self.events.push(Event::FromSource {
            source,
            returned: scene,
        });
        scene
    }

    fn release_source(&mut self, source: Option<Self::Source>) {
        self.events.push(Event::Release(source));
        if let Some(id) = source {
            self.release_owner(id);
        }
    }
}

#[test]
fn missing_and_canvas_scope() {
    let mut f = Fixture::new();
    let left = Some(0);
    let right = Some(1);

    assert_eq!(get_scene_by_name(&mut f, left, Some("absent")), None);
    assert_eq!(get_scene_by_name(&mut f, left, Some("")), None);

    let scene = f.add_entry(0, "lookup scene", Kind::Scene);
    assert_eq!(get_scene_by_name(&mut f, right, Some("lookup scene")), None);
    assert_eq!(get_scene_by_name(&mut f, left, Some("Lookup scene")), None);

    let found = get_scene_by_name(&mut f, left, Some("lookup scene"));
    assert_eq!(found, f.entries[scene].scene_id);
    assert_eq!(f.entries[scene].refs, 2);

    f.release_owner(scene);
    f.remove_from_table(scene);
    assert_eq!(get_scene_by_name(&mut f, left, Some("lookup scene")), None);
    f.release_owner(scene);
    assert!(f.expired(scene));
}

#[test]
fn same_name_in_distinct_canvases() {
    let mut f = Fixture::new();
    let a = f.add_entry(0, "same scene", Kind::Scene);
    let b = f.add_entry(1, "same scene", Kind::Scene);

    let found_a = get_scene_by_name(&mut f, Some(0), Some("same scene"));
    let found_b = get_scene_by_name(&mut f, Some(1), Some("same scene"));
    assert_eq!(found_a, f.entries[a].scene_id);
    assert_eq!(found_b, f.entries[b].scene_id);
    assert_ne!(found_a, found_b);
    assert_eq!(f.entries[a].refs, 2);
    assert_eq!(f.entries[b].refs, 2);

    f.release_owner(a);
    f.release_owner(b);
    f.remove_from_table(a);
    f.remove_from_table(b);
    f.release_owner(a);
    f.release_owner(b);
    assert!(f.expired(a));
    assert!(f.expired(b));
}

#[test]
fn successful_lookup_retains_exactly_one_reference() {
    let mut f = Fixture::new();
    let scene = f.add_entry(0, "retained scene", Kind::Scene);

    let found = get_scene_by_name(&mut f, Some(0), Some("retained scene"));
    assert_eq!(found, f.entries[scene].scene_id);
    assert_eq!(f.entries[scene].refs, 2);

    f.remove_from_table(scene);
    f.release_owner(scene);
    assert!(!f.expired(scene));
    assert_eq!(f.entries[scene].name, "retained scene");

    f.release_owner(scene);
    assert!(f.expired(scene));
}

#[test]
fn rejected_group_releases_lookup_reference() {
    let mut f = Fixture::new();
    let group = f.add_entry(0, "lookup group", Kind::Group);
    assert_eq!(f.entries[group].refs, 1);

    for _ in 0..3 {
        assert_eq!(
            get_scene_by_name(&mut f, Some(0), Some("lookup group")),
            None
        );
        assert_eq!(f.entries[group].refs, 1);
    }
    assert!(!f.expired(group));

    f.remove_from_table(group);
    f.release_owner(group);
    assert!(f.expired(group));
}

#[test]
fn rejected_non_scene_and_null_data_release_lookup_reference() {
    let mut f = Fixture::new();
    let input = f.add_entry(0, "mic", Kind::Input);
    let broken_scene = f.add_entry(0, "empty scene", Kind::SceneWithoutData);

    assert_eq!(get_scene_by_name(&mut f, Some(0), Some("mic")), None);
    assert_eq!(f.entries[input].refs, 1);

    assert_eq!(
        get_scene_by_name(&mut f, Some(0), Some("empty scene")),
        None
    );
    assert_eq!(f.entries[broken_scene].refs, 1);
}

#[test]
fn null_canvas_and_null_name_follow_c_call_order() {
    let mut f = Fixture::new();
    let _scene = f.add_entry(0, "existing", Kind::Scene);

    assert_eq!(get_scene_by_name(&mut f, None, Some("existing")), None);
    assert_eq!(
        f.events,
        [
            Event::Lookup {
                canvas: None,
                name: Some("existing".into()),
                returned: None,
            },
            Event::FromSource {
                source: None,
                returned: None,
            },
            Event::Release(None),
        ]
    );

    f.events.clear();
    assert_eq!(get_scene_by_name(&mut f, Some(0), None), None);
    assert_eq!(
        f.events,
        [
            Event::Lookup {
                canvas: Some(0),
                name: None,
                returned: None,
            },
            Event::FromSource {
                source: None,
                returned: None,
            },
            Event::Release(None),
        ]
    );
}

#[test]
fn exact_call_order_on_hit_and_rejection() {
    let mut f = Fixture::new();
    let scene = f.add_entry(0, "s", Kind::Scene);
    let group = f.add_entry(0, "g", Kind::Group);

    let hit = get_scene_by_name(&mut f, Some(0), Some("s"));
    assert_eq!(hit, f.entries[scene].scene_id);
    assert_eq!(
        f.events,
        [
            Event::Lookup {
                canvas: Some(0),
                name: Some("s".into()),
                returned: Some(scene),
            },
            Event::FromSource {
                source: Some(scene),
                returned: f.entries[scene].scene_id,
            },
        ]
    );

    f.events.clear();
    assert_eq!(get_scene_by_name(&mut f, Some(0), Some("g")), None);
    assert_eq!(
        f.events,
        [
            Event::Lookup {
                canvas: Some(0),
                name: Some("g".into()),
                returned: Some(group),
            },
            Event::FromSource {
                source: Some(group),
                returned: None,
            },
            Event::Release(Some(group)),
        ]
    );
}
