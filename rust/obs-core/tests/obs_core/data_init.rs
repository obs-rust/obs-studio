//! Tier 1 for `obs_init_data()` (#6539): the safe core over a recording
//! [`Host`]. Every branch of the original, step by step: the two init
//! values first, the eight recursive mutexes in order, each one failing in
//! turn (the later ones untouched, no tables, the flag as it was), and the
//! tables and flag after the last mutex.
use obs_core::data_init::{DataMutex, Host, init_data};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    InitMutexValues,
    InitMutex(DataMutex),
    InitTables,
    Valid,
}

use Step::*;

#[derive(Default)]
struct Recorder {
    /// The mutex that fails, if any.
    fail: Option<DataMutex>,
    valid: bool,
    steps: Vec<Step>,
}

impl Host for Recorder {
    fn init_mutex_values(&mut self) {
        self.steps.push(InitMutexValues);
    }
    fn init_mutex(&mut self, mutex: DataMutex) -> bool {
        self.steps.push(InitMutex(mutex));
        self.fail != Some(mutex)
    }
    fn init_tables(&mut self) {
        self.steps.push(InitTables);
        self.valid = true;
    }
    fn valid(&mut self) -> bool {
        self.steps.push(Valid);
        self.valid
    }
}

#[test]
fn data_init_mutex_order_is_the_originals() {
    use DataMutex::*;
    assert_eq!(
        DataMutex::ORDER,
        [
            Sources,
            AudioSources,
            Displays,
            Outputs,
            Encoders,
            Services,
            DrawCallbacks,
            Canvases
        ]
    );
    let indexes: Vec<u32> = DataMutex::ORDER.iter().map(|m| m.index()).collect();
    assert_eq!(indexes, [0, 1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn data_init_succeeds_in_the_originals_order() {
    let mut r = Recorder::default();
    assert!(init_data(&mut r));
    let mut expected = vec![InitMutexValues];
    expected.extend(DataMutex::ORDER.map(InitMutex));
    expected.extend([InitTables, Valid]);
    assert_eq!(r.steps, expected);
}

#[test]
fn data_init_sets_init_values_before_any_mutex() {
    let mut r = Recorder::default();
    init_data(&mut r);
    assert_eq!(r.steps.first(), Some(&InitMutexValues));
    assert_eq!(r.steps.iter().filter(|s| **s == InitMutexValues).count(), 1);
}

#[test]
fn data_init_stops_at_each_failed_mutex() {
    for (at, failing) in DataMutex::ORDER.into_iter().enumerate() {
        let mut r = Recorder {
            fail: Some(failing),
            ..Recorder::default()
        };
        assert!(!init_data(&mut r), "{failing:?}");
        let mut expected = vec![InitMutexValues];
        expected.extend(DataMutex::ORDER[..=at].iter().copied().map(InitMutex));
        expected.push(Valid);
        assert_eq!(r.steps, expected, "{failing:?}");
    }
}

#[test]
fn data_init_failure_returns_the_flag_it_found() {
    // The original returns data->valid on its failure path too, so a core
    // already marked valid answers true without the tables being redone.
    for failing in DataMutex::ORDER {
        let mut r = Recorder {
            fail: Some(failing),
            valid: true,
            ..Recorder::default()
        };
        assert!(init_data(&mut r), "{failing:?}");
        assert!(!r.steps.contains(&InitTables), "{failing:?}");
    }
}

#[test]
fn data_init_success_reads_the_flag_after_the_tables() {
    let mut r = Recorder::default();
    init_data(&mut r);
    assert_eq!(r.steps[r.steps.len() - 2..], [InitTables, Valid]);
}
