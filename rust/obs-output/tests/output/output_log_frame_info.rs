//! Tier 1 for `obs_output::output_log_frame_info` (#6716): `log_frame_info()`
//! on a model output, the order of its reads, the lines it logs and the
//! numbers each line prints.
use obs_output::output_log_frame_info::{LogFrameInfo, LogLine, log_frame_info};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Call {
    VideoCounts,
    StartingDrawn,
    StartingLagged,
    FramesDropped,
    TotalFrames,
    Log(LogLine),
}

/// The values the model returns, and every call it saw.
#[derive(Clone, Debug, Default)]
struct Model {
    drawn_now: u32,
    lagged_now: u32,
    starting_drawn: u32,
    starting_lagged: u32,
    dropped: i32,
    total: i32,
    calls: Vec<Call>,
}

impl LogFrameInfo for Model {
    fn video_counts(&mut self) -> (u32, u32) {
        self.calls.push(Call::VideoCounts);
        (self.drawn_now, self.lagged_now)
    }
    fn starting_drawn(&mut self) -> u32 {
        self.calls.push(Call::StartingDrawn);
        self.starting_drawn
    }
    fn starting_lagged(&mut self) -> u32 {
        self.calls.push(Call::StartingLagged);
        self.starting_lagged
    }
    fn frames_dropped(&mut self) -> i32 {
        self.calls.push(Call::FramesDropped);
        self.dropped
    }
    fn total_frames(&mut self) -> i32 {
        self.calls.push(Call::TotalFrames);
        self.total
    }
    fn log(&mut self, line: LogLine) {
        self.calls.push(Call::Log(line));
    }
}

fn model(drawn: (u32, u32), lagged: (u32, u32), dropped: i32, total: i32) -> Model {
    Model {
        drawn_now: drawn.1,
        starting_drawn: drawn.0,
        lagged_now: lagged.1,
        starting_lagged: lagged.0,
        dropped,
        total,
        ..Model::default()
    }
}

/// The reads, in the C's order.
const READS: [Call; 5] = [
    Call::VideoCounts,
    Call::StartingDrawn,
    Call::StartingLagged,
    Call::FramesDropped,
    Call::TotalFrames,
];

fn run(mut m: Model) -> Vec<LogLine> {
    log_frame_info(&mut m);
    assert_eq!(m.calls[..5], READS, "reads in the C's order, once each");
    m.calls[5..]
        .iter()
        .map(|c| match c {
            Call::Log(line) => *line,
            other => panic!("read after the logging started: {other:?}"),
        })
        .collect()
}

#[test]
fn nothing_dropped_nothing_lagged() {
    let lines = run(model((100, 400), (7, 7), 0, 300));
    assert_eq!(
        lines,
        [
            LogLine::Stopping,
            LogLine::Output { frames: 300 },
            LogLine::Drawn { frames: 300 },
        ]
    );
}

#[test]
fn dropped_frames_log_the_attempted_count_and_the_drop_line() {
    let lines = run(model((0, 300), (0, 0), 30, 300));
    assert_eq!(
        lines,
        [
            LogLine::Stopping,
            LogLine::OutputAttempted {
                frames: 270,
                total: 300,
            },
            LogLine::Drawn { frames: 300 },
            LogLine::Dropped {
                dropped: 30,
                percentage: 10.0,
            },
        ]
    );
}

#[test]
fn lagged_frames_log_the_attempted_drawn_count_and_the_lag_line() {
    let lines = run(model((10, 210), (5, 55), 0, 200));
    assert_eq!(
        lines,
        [
            LogLine::Stopping,
            LogLine::Output { frames: 200 },
            LogLine::DrawnAttempted {
                frames: 150,
                drawn: 200,
            },
            LogLine::Lagged {
                lagged: 50,
                percentage: 25.0,
            },
        ]
    );
}

#[test]
fn both_lag_line_before_drop_line() {
    let lines = run(model((0, 1000), (0, 1), 3, 1000));
    assert_eq!(
        lines,
        [
            LogLine::Stopping,
            LogLine::OutputAttempted {
                frames: 997,
                total: 1000,
            },
            LogLine::DrawnAttempted {
                frames: 999,
                drawn: 1000,
            },
            LogLine::Lagged {
                lagged: 1,
                percentage: 0.1,
            },
            LogLine::Dropped {
                dropped: 3,
                percentage: 0.3,
            },
        ]
    );
}

#[test]
fn counters_wrap_since_the_start() {
    // The drawn counter wrapped past u32::MAX while the output ran.
    let lines = run(model((u32::MAX - 9, 20), (u32::MAX, 4), 0, 30));
    assert_eq!(
        lines,
        [
            LogLine::Stopping,
            LogLine::Output { frames: 30 },
            LogLine::DrawnAttempted {
                frames: 25,
                drawn: 30,
            },
            LogLine::Lagged {
                lagged: 5,
                percentage: 5.0 / 30.0 * 100.0,
            },
        ]
    );
}

#[test]
fn negative_plugin_count_logs_more_output_than_attempted() {
    // Kept, characterized: a plugin returning a negative count.
    let lines = run(model((0, 10), (0, 0), -5, 10));
    assert_eq!(
        lines,
        [
            LogLine::Stopping,
            LogLine::OutputAttempted {
                frames: 15,
                total: 10,
            },
            LogLine::Drawn { frames: 10 },
            LogLine::Dropped {
                dropped: -5,
                percentage: -50.0,
            },
        ]
    );
}

#[test]
fn drops_with_no_frames_given_log_the_plain_line_only() {
    let lines = run(model((0, 0), (0, 0), 4, 0));
    assert_eq!(
        lines,
        [
            LogLine::Stopping,
            LogLine::Output { frames: 0 },
            LogLine::Drawn { frames: 0 },
        ]
    );
}

#[test]
fn nothing_drawn_logs_no_lag_line() {
    let lines = run(model((50, 50), (0, 9), 0, 0));
    assert_eq!(
        lines,
        [
            LogLine::Stopping,
            LogLine::Output { frames: 0 },
            LogLine::Drawn { frames: 0 },
        ]
    );
}

proptest! {
    /// Any counters: the reads in order, "stopping" first, then the lines
    /// in the C's order with the numbers of the stop statistics.
    #[test]
    fn lines_follow_the_stop_statistics(
        drawn in any::<(u32, u32)>(),
        lagged in any::<(u32, u32)>(),
        dropped in any::<i32>(),
        total in any::<i32>(),
    ) {
        let lines = run(model(drawn, lagged, dropped, total));
        let s = obs_output::stop_stats::stats(obs_output::stop_stats::Counts {
            total_frames: drawn.1,
            lagged_frames: lagged.1,
            starting_drawn: drawn.0,
            starting_lagged: lagged.0,
            dropped,
            total,
        });
        let mut expected = vec![LogLine::Stopping];
        expected.push(if s.total_line.is_attempted() {
            LogLine::OutputAttempted { frames: s.total_line.first(), total }
        } else {
            LogLine::Output { frames: s.total_line.first() }
        });
        expected.push(if s.drawn_line.is_attempted() {
            LogLine::DrawnAttempted { frames: s.drawn_line.first(), drawn: s.drawn }
        } else {
            LogLine::Drawn { frames: s.drawn_line.first() }
        });
        if s.lag_line {
            expected.push(LogLine::Lagged { lagged: s.lagged, percentage: s.percentage_lagged });
        }
        if s.drop_line {
            expected.push(LogLine::Dropped { dropped, percentage: s.percentage_dropped });
        }
        prop_assert_eq!(lines, expected);
    }
}
