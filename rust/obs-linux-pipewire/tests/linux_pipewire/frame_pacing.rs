//! Tier 1 for the frame pacer.

use obs_linux_pipewire::frame_pacing::{FRAME_NONE, FramePacer};

#[test]
fn nothing_is_drawn_before_the_first_frame() {
    let mut pacer = FramePacer::new();
    assert_eq!(pacer.tick(), (FRAME_NONE, FRAME_NONE));
    assert_eq!(pacer.push(1), FRAME_NONE);
    assert_eq!(pacer.tick(), (1, FRAME_NONE));
    // Without a new frame the old one stays.
    assert_eq!(pacer.tick(), (1, FRAME_NONE));
}

/// Two frames in one interval are drawn on two ticks.
#[test]
fn a_burst_of_two_loses_no_frame() {
    let mut pacer = FramePacer::new();
    pacer.push(1);
    pacer.push(2);
    assert_eq!(pacer.tick(), (1, FRAME_NONE));
    assert_eq!(pacer.tick(), (2, 1));
}

#[test]
fn a_third_waiting_frame_replaces_the_oldest() {
    let mut pacer = FramePacer::new();
    assert_eq!(
        [1, 2, 3].map(|frame| pacer.push(frame)),
        [FRAME_NONE, FRAME_NONE, 1]
    );
    assert_eq!(pacer.tick(), (2, FRAME_NONE));
}

/// With two frames in every interval, the fifth frame of three intervals
/// starts to replace the waiting one, so each tick draws the newest.
#[test]
fn a_faster_source_shows_its_newest_frame() {
    let mut pacer = FramePacer::new();
    let mut drawn = Vec::new();
    for tick in 0..6u64 {
        pacer.push(tick * 2 + 1);
        pacer.push(tick * 2 + 2);
        drawn.push(pacer.tick().0);
    }
    assert_eq!(drawn, [1, 3, 6, 8, 10, 12]);
}

#[test]
fn flush_hands_back_every_held_frame_and_starts_over() {
    let mut pacer = FramePacer::new();
    pacer.push(1);
    pacer.tick();
    pacer.push(2);
    pacer.push(3);
    assert_eq!(pacer.flush(), ([2, 3, 1, FRAME_NONE], 3));
    assert_eq!(pacer.flush(), ([FRAME_NONE; 4], 0));
    assert_eq!(pacer.tick(), (FRAME_NONE, FRAME_NONE));
}
